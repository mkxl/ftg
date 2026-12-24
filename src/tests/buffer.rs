use crate::buffer::Buffer;
use mkutils::{PointUsize, Rope};

#[test]
fn measures_unterminated_line_across_chunks_after_edits_and_reload() {
    let mut buffer = Buffer::new();
    let long_line = "é".repeat(650);

    assert_eq!(buffer.content_size(), PointUsize::new(0, 1));
    buffer.rope_mut().insert(0, &format!("one\r\n{long_line}"));
    assert_eq!(buffer.content_size(), PointUsize::new(650, 2));
    buffer.rope_mut().delete(4..652);
    // The remaining "one\r\n" row includes the selectable newline cell.
    assert_eq!(buffer.content_size(), PointUsize::new(4, 2));
    buffer.set_rope(Rope::new());
    assert_eq!(buffer.content_size(), PointUsize::new(0, 1));
}
