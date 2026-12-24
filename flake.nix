{
  description = "moco — composable plugin framework";

  inputs = {
    jig.url = "github:edger-dev/jig";
    nixpkgs.follows = "jig/nixpkgs";
  };

  outputs = { self, jig, nixpkgs }:
    let
      workspace = jig.lib.mkWorkspace
        {
          pname = "moco";
          src = ./.;
          extraDevPackages = pkgs: [
            pkgs.openssl
            pkgs.libxkbcommon
            pkgs.libGL
            pkgs.wayland
            pkgs.skia
            pkgs.freetype
            pkgs.fontconfig
          ];
        }
        {
          rust = {
            # The packaging modules are NixOS / Home Manager modules, not Rust
            # sources; `moco-node`'s architecture tests read them.
            extraSrc = [ "crates/moco-node/packaging" ];
            wasm = true;
          };
          docs = {};
          kinora = {};
        };

      # jig's rust jig has no `nativeCheckInputs` passthrough, but the test
      # suite drives real `git` repositories (moco-hub, moco-repo, moco-nix),
      # and `moco-place-s3` builds a TLS-capable S3 client that needs a system
      # CA bundle (absent in the Nix sandbox). Wrap the package (and the
      # identical `build` check) so crane's sandbox check phase has git on
      # PATH and a CA bundle to load.
      withCheckTools = pkg: pkgs: pkg.overrideAttrs (prev: {
        nativeCheckInputs = (prev.nativeCheckInputs or [ ]) ++ [ pkgs.git ];
        SSL_CERT_FILE = "${pkgs.cacert}/etc/ssl/certs/ca-bundle.crt";
      });
    in
    workspace // {
      packages = nixpkgs.lib.mapAttrs (system: packages:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          moco = withCheckTools packages.moco pkgs;
        in
        packages // { moco = moco; default = moco; }
      ) workspace.packages;

      checks = nixpkgs.lib.mapAttrs (system: checks:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        checks // { build = withCheckTools checks.build pkgs; }
      ) workspace.checks;

      # moco-node as a NixOS system service; see the module for options.
      nixosModules.moco-node = { lib, pkgs, ... }: {
        imports = [ ./crates/moco-node/packaging/nixos-module.nix ];
        services.moco-node.package = lib.mkDefault
          self.packages.${pkgs.stdenv.hostPlatform.system}.moco;
      };

      # moco-node as a Home Manager user service; see the module for options.
      homeModules.moco-node = { lib, pkgs, ... }: {
        imports = [ ./crates/moco-node/packaging/home-module.nix ];
        services.moco-node.package = lib.mkDefault
          self.packages.${pkgs.stdenv.hostPlatform.system}.moco;
      };
    };
}
