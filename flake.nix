{
  description = "moco — composable plugin framework";

  inputs = {
    jig.url = "github:edger-dev/jig";
  };

  outputs = { self, jig }:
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
    in
    workspace // {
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
