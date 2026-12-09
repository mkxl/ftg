# Terminal Resize Latency Investigation

## Status

The fixes described in this document were implemented by commit
[`6eb6afa`](https://github.com/mkxl/ftg/commit/6eb6afa) (`fix editor latency after terminal resize`).

This investigation began with the observation that editor input latency could become worse during, or remain worse
briefly after, an interactive terminal resize. The review traced terminal events from the client through the server,
Ratatui rendering, socket output, and the client terminal writer.

## Executive Summary

There was no evidence of a permanent per-resize task leak, lock leak, or application collection that grew on every
resize. The degradation came from several interacting sources:

1. Every resize event was applied immediately, even when a newer resize was already waiting.
2. Ratatui resize operations clear the viewport, resize both screen buffers, and force the next frame to be redrawn.
3. A 15 ms Tokio interval used the default burst behavior, so expensive frames could be followed by several immediate
   catch-up frames.
4. Every window was rendered on every tick, even when nothing had changed.
5. Rendering and socket delivery were awaited in the main server loop, directly delaying input processing.
6. Gutter rendering built line-number text for the rest of the file rather than only the visible rows.
7. Tabs and terminal metadata performed avoidable work on every frame.

The combination explains two different symptoms:

- **Transient degradation after resizing:** stale resize events, resize-generated terminal output, a full redraw, and
  burst catch-up ticks all had to drain.
- **Persistent degradation after enlarging the terminal:** unconditional rendering and Ratatui buffer work scaled with
  the new terminal area.

The implemented changes coalesce resize events, skip missed ticks, redraw only invalidated windows, bound rendering to
visible content, and suppress redundant output.

## Runtime Path

### 1. Client-side event forwarding

The client creates a Crossterm event stream and forwards every event over the Unix socket:

- `src/client.rs:23-35`

Rendered byte vectors travel in the opposite direction and are synchronously written and flushed to the real terminal:

- `src/client.rs:33-35`

This makes the server responsible for rendering ANSI output while the client acts as a terminal-event and terminal-byte
bridge.

### 2. Server event loop

The server selects between:

- accepting clients,
- receiving one client event,
- processing the 15 ms tick,
- and completing background buffer operations.

See `src/server.rs:255-265`.

Tick handling still drives key-map timing, but drawing is now conditional. The interval is created with
`MissedTickBehavior::Skip`:

- `src/server.rs:53`
- `src/server.rs:60-61`

### 3. Per-window state

Each window owns:

- its socket,
- an in-memory terminal,
- key-map state,
- tab and view state,
- a pending terminal size,
- a redraw-invalidated flag,
- and an optional redraw deadline.

See `src/window.rs:38-48`.

Resize events now replace `pending_terminal_size` and invalidate the window instead of resizing Ratatui immediately:

- `src/window.rs:240-244`

The latest pending size is applied immediately before the next eligible redraw:

- `src/window.rs:98-107`
- `src/window.rs:268-280`

## Detailed Findings

### 1. Resize events were not coalesced

**Severity:** High  
**Type:** Confirmed transient latency source

Before the fix, every `CrosstermEvent::Resize` immediately called `Terminal::resize`. Interactive terminal resizing can
produce many intermediate dimensions, most of which are obsolete before they are ever presented.

Ratatui's explicit resize path:

1. resizes both internal cell buffers,
2. clears the viewport,
3. resets the previous comparison buffer,
4. and therefore forces the next frame to be emitted as a full redraw.

Applying every intermediate size caused repeated work proportional to the terminal area. It could also queue clear
commands in the in-memory Crossterm backend until the next draw extracted those bytes.

#### Fix

`Window` stores only the most recent requested dimensions:

- `src/window.rs:45`
- `src/window.rs:240-242`

On the next tick, `apply_pending_terminal_resize` compares the requested dimensions with the current dimensions and only
resizes when they differ:

- `src/window.rs:98-107`

This gives resize handling "latest value wins" semantics.

### 2. Missed ticks could cause catch-up redraw storms

**Severity:** High  
**Type:** Confirmed compounding behavior

The render/key-map interval has a 15 ms period. Tokio intervals default to `MissedTickBehavior::Burst`, which yields
overdue ticks as quickly as possible until the interval catches up.

An expensive full frame could therefore produce this sequence:

1. Resize invalidates Ratatui's diff baseline.
2. Rendering and sending the full frame takes longer than 15 ms.
3. Several tick deadlines are missed.
4. Subsequent ticks become immediately ready.
5. More frames are rendered while input events wait in the event pipeline.

#### Fix

The server explicitly uses `MissedTickBehavior::Skip`:

- `src/server.rs:60-61`

Old frame deadlines are discarded instead of replayed.

### 3. Every window was redrawn continuously

**Severity:** High  
**Type:** Confirmed persistent latency source

Previously, every 15 ms tick rebuilt every window regardless of whether visible state had changed. Ratatui could avoid
writing unchanged cells, but it still had to:

- reset a screen-sized cell buffer,
- execute layout and widget rendering,
- traverse the visible text,
- compare the previous and current buffers,
- serialize a frame,
- and pass the result through the socket path.

This made idle work scale with `width * height`. Enlarging a terminal could therefore create a persistent increase in
CPU use and input-to-display latency even after the resize event queue was empty.

#### Fix

Each `Window` now tracks `redraw_requested`:

- `src/window.rs:46`
- `src/window.rs:86-88`

The tick still processes key-map timing and pending resizes, but it draws only if the window is invalidated or a UI
deadline has elapsed:

- `src/window.rs:254-291`

New windows begin invalidated, and relevant input, commands, loading completion, and shared-buffer mutations request
redraws:

- `src/window.rs:59-61`
- `src/window.rs:81-88`
- `src/window.rs:227-243`
- `src/server.rs:168-192`
- `src/server.rs:243-250`

### 4. Rendering blocked the main event loop

**Severity:** High  
**Type:** Confirmed architectural latency source

The server processes input and ticks in the same `tokio::select!`. Tick handling awaits rendering and socket delivery
before returning to the select:

- `src/server.rs:207-226`
- `src/server.rs:255-265`
- `src/window.rs:273-284`

During an expensive frame, the server cannot process keyboard, mouse, or additional resize events. The client also
writes and flushes received bytes synchronously:

- `src/client.rs:33-35`

This creates head-of-line blocking: full resize frames increase event latency precisely when the event queue is most
active.

#### Mitigation

The fix does not change the single-loop architecture, but it greatly reduces how often that expensive path runs:

- resize bursts become one resize,
- missed ticks are skipped,
- unchanged windows are not drawn,
- and empty output is not sent.

Decoupling each client's rendering/output from the server loop remains possible future work.

### 5. Gutter generation scaled with file length

**Severity:** High  
**Type:** Confirmed independent latency amplifier

The old gutter path started at the vertical scroll offset but used the buffer's full line count as the generated range
length. It created a formatted `String` and styled text line for approximately every remaining file line on every frame,
even though Ratatui displayed only the viewport-height subset.

For a large file, this could dominate the 15 ms frame budget. It was not caused by resizing, but it made resize-triggered
full frames much more likely to miss deadlines.

#### Fix

Gutter generation now computes:

```text
min(buffer lines remaining after the scroll offset, visible gutter height)
```

See:

- `src/window_render_state.rs:175-191`
- `src/window_render_state.rs:208`

Work and allocations now scale with visible rows rather than total file length.

### 6. Tab rendering processed off-screen tabs

**Severity:** Medium  
**Type:** Confirmed avoidable work

The tab renderer skipped tabs before the current scroll offset but continued iterating over all tabs after it. Ratatui
clipped off-screen output, but the editor still constructed titles, file paths, paragraphs, borders, and styles.

#### Fix

The renderer computes the number of tab cards that can intersect the visible area and applies `.take(...)`:

- `src/tabs_view.rs:70-86`

Tab widget construction is now bounded by viewport height.

### 7. Unchanged metadata and empty frames were sent

**Severity:** Medium  
**Type:** Confirmed transport overhead

The old draw path emitted a terminal-title command every frame and sent the resulting byte vector even when Ratatui had
no changed cells. This kept the socket, serialization, client write, and terminal flush path active during otherwise
unchanged frames.

#### Fix

`WindowRenderState` caches the latest title and only emits a title command when it changes:

- `src/window_render_state.rs:268-273`

`Window` sends the byte vector only when it is non-empty:

- `src/window.rs:282-284`

### 8. Scrollbar expiry required a future redraw

**Severity:** Medium  
**Type:** Correctness requirement introduced by invalidated rendering

Continuous rendering previously guaranteed that a temporary scrollbar would eventually disappear after its one-second
timeout. Once rendering became invalidation-driven, the editor needed an explicit future redraw for that transition.

#### Fix

Windows store a `redraw_deadline`:

- `src/window.rs:47`
- `src/window.rs:90-96`

Actual keyboard and mouse scrolling schedules the expiry redraw after scroll state is updated:

- `src/window.rs:116-149`
- `src/window.rs:184-215`

When the deadline elapses, one frame removes the scrollbar and clears the deadline:

- `src/window.rs:270-290`

Ordinary typing and mouse events request immediate redraws but do not postpone scrollbar expiry.

### 9. Shared buffers require cross-window invalidation

**Severity:** Medium  
**Type:** Correctness requirement introduced by invalidated rendering

Multiple windows can display the same buffer. Redrawing only the window that received a key would leave other windows
stale after a shared buffer mutation.

#### Fix

`WindowMap::request_redraw` invalidates all windows:

- `src/window_map.rs:32-34`

The server invokes it after key processing, delayed mutating commands, and asynchronous buffer loading:

- `src/server.rs:168-192`
- `src/server.rs:207-224`
- `src/server.rs:243-250`

This is intentionally conservative: some non-mutating key events may invalidate more windows than necessary, but shared
content remains correct.

## Persistent and Transient State Assessment

### Confirmed transient accumulation

- Resize events may wait in Crossterm or socket buffers before the server receives them.
- A resize causes a full redraw and a larger-than-normal output frame.
- Socket backpressure and client terminal flushing can delay subsequent processing.
- Before the fix, missed interval ticks could become immediately ready.

### Confirmed persistent effects

- Larger current dimensions increase the cost of any full frame.
- Ratatui maintains two terminal-sized cell buffers.
- Ratatui buffer vectors retain peak capacity after shrinking because shrinking truncates their lengths without
  necessarily releasing capacity.

Retained capacity increases memory use but does not make ordinary loops traverse cells outside the current terminal
area. It is therefore not, by itself, a strong explanation for sustained CPU latency after shrinking back to the
original size.

### No evidence found

The investigation found no resize-driven:

- task spawning leak,
- mutex or read/write-lock contention,
- application vector or map that appended one entry per resize,
- unbounded resize-specific application channel,
- or permanent history of old dimensions.

## Remaining Risks

### Sequential multi-window rendering

`WindowMap::on_tick` processes windows sequentially, and each window awaits its socket send:

- `src/window_map.rs:44-54`
- `src/window.rs:273-284`

A slow or backpressured client can therefore delay other clients and the main event loop. Per-window output tasks or
bounded "latest frame" mailboxes could isolate clients, but would require a larger architectural change.

### Client terminal write latency

The client writes and flushes each frame on the same loop that forwards terminal events:

- `src/client.rs:33-35`

A slow terminal can delay forwarding new input. Separating event forwarding from output writes would reduce that
coupling.

### Peak allocation retention

Ratatui's two screen buffers may retain capacity for the largest observed terminal. This is normally acceptable, but
extreme dimensions or many simultaneous clients could retain significant memory.

### Conservative global invalidation

All windows are invalidated for key events to preserve shared-buffer correctness. Tracking whether a command actually
mutated shared content would reduce unnecessary cross-window redraws.

## Verification

The implementation was checked with the repository's pinned nightly toolchain:

```sh
cargo fmt --check
cargo clippy --all-targets --all-features
cargo test
```

All checks passed. The repository currently has no unit or integration tests, so `cargo test` validates compilation and
runs an empty binary test harness.

## Recommended Regression Coverage

Future tests and benchmarks should include:

1. **Resize burst**
   - Send many dimensions before a tick.
   - Verify only the final dimensions are applied.

2. **Duplicate resize**
   - Send the current dimensions repeatedly.
   - Verify Ratatui's internal resize path is not invoked for unchanged dimensions.

3. **Missed tick behavior**
   - Simulate a frame taking longer than 15 ms.
   - Verify stale frame deadlines are skipped rather than replayed.

4. **Idle rendering**
   - Verify an unchanged window does not draw or send frames on every tick.

5. **Scrollbar expiry**
   - Scroll once, advance time beyond the timeout, and verify exactly one cleanup redraw.
   - Verify ordinary typing does not postpone the cleanup frame.

6. **Large-file gutter**
   - Render a file with many lines in a small viewport.
   - Verify line-number generation is bounded by viewport height.

7. **Many tabs**
   - Render many tabs in a short viewport.
   - Verify widget construction is bounded by the number of visible tab cards.

8. **Shared buffer**
   - Display one buffer in multiple windows, mutate it in one, and verify every affected window is invalidated.

9. **Slow client**
   - Backpressure one client's receive path and measure latency for another client.

10. **End-to-end latency**
    - Measure time from client resize observation to final frame flush, with one and multiple windows.

## Suggested Instrumentation

If latency reports continue, add tracing around:

- resize events received and dimensions applied,
- count of resize events coalesced,
- frame dimensions,
- render duration,
- generated byte count,
- socket send duration,
- client write and flush duration,
- tick lateness,
- and per-window invalidation reasons.

These measurements would distinguish CPU-bound rendering from socket or terminal backpressure without relying on
subjective input-latency observations.
