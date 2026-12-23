# moco-node as a Home Manager user service.
#
# The User Manager counterpart of ./nixos-module.nix: the same
# `services.moco-node` options, running under `systemd.user.services.moco-node`.
# Start at boot needs lingering (`users.users.<name>.linger = true`).
{ config, lib, pkgs, ... }:
let
  cfg = config.services.moco-node;

  configPath =
    if cfg.configFile != null then cfg.configFile
    else if cfg.configText != null then pkgs.writeText "moco-node.styx" cfg.configText
    else null;

  environment = lib.mapAttrsToList (k: v: "${k}=${v}") (
    cfg.extraEnvironment
    // cfg.proxyEnv
    // lib.optionalAttrs (cfg.nodeId != null) { NODE_ID = cfg.nodeId; }
    // lib.optionalAttrs (cfg.privateKeyFile != null) {
      HUB_PRIVATE_KEY_FILE = cfg.privateKeyFile;
    }
    // lib.optionalAttrs (cfg.statusIntervalSecs != null) {
      MOCO_STATUS_INTERVAL_SECS = toString cfg.statusIntervalSecs;
    }
    // {
      NODE_LINK = cfg.link;
      HUB_ADDR = cfg.hubAddr;
    }
  )
  ++ lib.optional (configPath != null) "MOCO_NODE_CONFIG=${toString configPath}";
in
{
  options.services.moco-node = {
    enable = lib.mkEnableOption "the moco-node fleet node daemon";

    package = lib.mkOption {
      type = lib.types.package;
      description = "Package providing `moco-node`.";
    };

    nodeId = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "Node id; null keeps the daemon's default, the hostname.";
    };

    link = lib.mkOption {
      type = lib.types.str;
      default = "stable";
      description = "Node link label (`NODE_LINK`).";
    };

    hubAddr = lib.mkOption {
      type = lib.types.str;
      example = "10.100.0.1:15400";
      description = "Address of the hub this node reverse-dials (`HUB_ADDR`).";
    };

    privateKeyFile = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "/run/secrets/moco-hub-user.key";
      description = "This node's private Ed25519 key for signed hub authentication.";
    };

    environmentFile = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = lib.literalExpression "[ \"/run/secrets/moco-node.env\" ]";
      description = ''
        `EnvironmentFile=` entries for the service; use one for secrets such as
        `HUB_AUTH_TOKEN`, which must not appear in the Nix store.
      '';
    };

    configFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      example = "/etc/moco-node.styx";
      description = "Path of a Styx `moco-node` config file (`MOCO_NODE_CONFIG`).";
    };

    configText = lib.mkOption {
      type = lib.types.nullOr lib.types.lines;
      default = null;
      description = ''
        Inline Styx config written to the store and passed as
        `MOCO_NODE_CONFIG`. Ignored when `configFile` is set.
      '';
    };

    statusIntervalSecs = lib.mkOption {
      type = lib.types.nullOr lib.types.ints.positive;
      default = null;
      description = "Interval between period status snapshots (`MOCO_STATUS_INTERVAL_SECS`).";
    };

    proxyEnv = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      default = { };
      example = { HTTPS_PROXY = "http://127.0.0.1:8080"; NO_PROXY = "127.0.0.1,localhost"; };
      description = ''
        Explicit proxy environment for the service (`HTTP_PROXY`, `HTTPS_PROXY`,
        `NO_PROXY`, ... per RFC-0008 Tier 1), merged into `Service.Environment`.
      '';
    };

    extraEnvironment = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      default = { };
      description = "Extra environment variables for the service.";
    };
  };

  config = lib.mkIf cfg.enable {
    systemd.user.services.moco-node = {
      # No network ordering: a user manager has no network-online.target, and
      # the daemon reverse-dials the hub forever, so it needs none.
      Unit.Description = "moco-node — the fleet node daemon";

      Service = {
        Type = "simple";
        ExecStart = "${cfg.package}/bin/moco-node";
        Restart = "on-failure";
        RestartSec = 5;
        Environment = environment;
        EnvironmentFile = cfg.environmentFile;
      };

      Install.WantedBy = [ "default.target" ];
    };
  };
}
