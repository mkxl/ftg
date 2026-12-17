{
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane/2510f2c";  # TODO: [https://github.com/crossterm-rs/crossterm/pull/1099]
  };
  outputs =
    {
      self,
      crane,
      flake-utils,
      nixpkgs,
      rust-overlay,
    }:
    flake-utils.lib.eachDefaultSystem (
      system:
      let
        rust-toolchain-overlay = import rust-overlay;
        pkgs = import nixpkgs {
          system = system;
          overlays = [ rust-toolchain-overlay ];
        };
        get-rust-toolchain = pkgs: pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        crane-lib = (crane.mkLib pkgs).overrideToolchain get-rust-toolchain;
      in
      {
        packages.default = crane-lib.buildPackage {
          src = crane-lib.cleanCargoSource ./.;
        };
        devShells.default = crane-lib.devShell {
          nativeBuildInputs = [
            pkgs.tokio-console
          ];
        };
        formatter = pkgs.nixfmt;
      }
    );
}
