{
  inputs = {
    crane.url = "github:ipetkov/crane/2510f2c";  # TODO: [https://github.com/crossterm-rs/crossterm/pull/1099]
    flake-rs = {
      url = "github:mkxl/flake-rs";
      inputs.crane.follows = "crane";
    };
  };
  outputs =
    {
      self,
      crane,
      flake-rs,
    }:
    flake-rs.lib.mk {
      src-dirpath = ./.;
      get-dev-shell-native-build-inputs = pkgs: [
        pkgs.tokio-console
      ];
    };
}
