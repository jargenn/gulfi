self:
{
  config,
  lib,
  pkgs,
  ...
}:
let
  cfg = config.services.gulfi;
  yamlFormat = pkgs.formats.yaml { };

  gulfiSettingsType = lib.types.submodule {
    options = {
      app_settings = lib.mkOption {
        default = { };
        description = "HTTP server and logging settings.";
        type = lib.types.submodule {
          options = {
            name = lib.mkOption {
              type = lib.types.str;
              default = "gulfi";
              description = "Application name reported in logs and runtime config.";
            };
            host = lib.mkOption {
              type = lib.types.str;
              default = "127.0.0.1";
              description = "IP address to bind the Gulfi server to.";
            };
            port = lib.mkOption {
              type = lib.types.port;
              default = 3000;
              description = "TCP port to bind the Gulfi server to.";
            };
            log_level = lib.mkOption {
              type = lib.types.str;
              default = "info";
              description = "Tracing log level filter (e.g. info, debug, warn).";
            };
            log_file = lib.mkOption {
              type = lib.types.nullOr lib.types.path;
              default = null;
              description = "Optional log file path (null disables file logging so journald handles logs).";
            };
            log_format = lib.mkOption {
              type = lib.types.enum [
                "compact"
                "json"
              ];
              default = "json";
              description = "Console log format emitted to journald.";
            };
            open_browser = lib.mkOption {
              type = lib.types.bool;
              default = false;
              description = "Whether to open a browser on startup (keep false for headless servers).";
            };
          };
        };
      };

      db_settings = lib.mkOption {
        default = { };
        description = "SQLite database settings.";
        type = lib.types.submodule {
          options = {
            path = lib.mkOption {
              type = lib.types.path;
              default = "${cfg.dataDir}/gulfi.db";
              defaultText = lib.literalExpression ''"\${config.services.gulfi.dataDir}/gulfi.db"'';
              description = "Path to the SQLite database file.";
            };
          };
        };
      };

      embedding_provider = lib.mkOption {
        default = { };
        description = "OpenAI-compatible embedding provider settings (pass auth_token via environmentFile).";
        type = lib.types.submodule {
          options = {
            endpoint_url = lib.mkOption {
              type = lib.types.str;
              default = "https://api.openai.com/v1/embeddings";
              description = "OpenAI-compatible embeddings endpoint URL.";
            };
            model = lib.mkOption {
              type = lib.types.str;
              default = "text-embedding-3-small";
              description = "Embedding model identifier.";
            };
            dimensions = lib.mkOption {
              type = lib.types.nullOr lib.types.ints.positive;
              default = null;
              description = "Optional output vector dimension override.";
            };
            encoding_format = lib.mkOption {
              type = lib.types.nullOr lib.types.str;
              default = null;
              description = "Optional encoding format (e.g. float, base64).";
            };
            chunk_size = lib.mkOption {
              type = lib.types.ints.positive;
              default = 512;
              description = "Number of rows per embedding request.";
            };
            concurrency = lib.mkOption {
              type = lib.types.ints.positive;
              default = 4;
              description = "Maximum concurrent embedding requests.";
            };
            base_delay_secs = lib.mkOption {
              type = lib.types.ints.positive;
              default = 2;
              description = "Base exponential backoff delay in seconds on rate limits.";
            };
          };
        };
      };

      auth_settings = lib.mkOption {
        default = { };
        description = "Authentication settings (pass password/api_token via environmentFile, not Nix store).";
        type = lib.types.submodule {
          options = {
            session_ttl_hours = lib.mkOption {
              type = lib.types.ints.positive;
              default = 168;
              description = "Session cookie lifetime in hours.";
            };
            allow_unauthenticated_remote = lib.mkOption {
              type = lib.types.bool;
              default = false;
              description = "Allow binding a non-loopback address without authentication (not recommended).";
            };
          };
        };
      };

      tls_settings = lib.mkOption {
        default = { };
        description = "Built-in TLS termination settings.";
        type = lib.types.submodule {
          options = {
            cert_path = lib.mkOption {
              type = lib.types.nullOr lib.types.path;
              default = null;
              example = "/var/lib/acme/example.com/fullchain.pem";
              description = "Path to the PEM-encoded TLS certificate chain.";
            };
            key_path = lib.mkOption {
              type = lib.types.nullOr lib.types.path;
              default = null;
              example = "/var/lib/acme/example.com/key.pem";
              description = "Path to the PEM-encoded TLS private key.";
            };
            redirect_http_port = lib.mkOption {
              type = lib.types.nullOr lib.types.port;
              default = null;
              example = 80;
              description = "Optional HTTP port that redirects all requests to HTTPS with 308.";
            };
          };
        };
      };

      branding_settings = lib.mkOption {
        default = { };
        description = "Login page branding image settings (falls back to embedded defaults when null).";
        type = lib.types.submodule {
          options = {
            logo_path = lib.mkOption {
              type = lib.types.nullOr lib.types.path;
              default = null;
              example = "/etc/gulfi/logo.png";
              description = "Optional path to a custom logo image shown on the left side of the login page.";
            };
            login_image_path = lib.mkOption {
              type = lib.types.nullOr lib.types.path;
              default = null;
              example = "/etc/gulfi/login-preview.png";
              description = "Optional path to a custom showcase image shown on the right side of the login page.";
            };
          };
        };
      };
    };
  };

  tlsEnabled = cfg.settings.tls_settings.cert_path != null && cfg.settings.tls_settings.key_path != null;
  redirectPort = cfg.settings.tls_settings.redirect_http_port;
  brandingReadOnlyPaths =
    lib.optional (cfg.settings.branding_settings.logo_path != null) cfg.settings.branding_settings.logo_path
    ++ lib.optional (cfg.settings.branding_settings.login_image_path != null) cfg.settings.branding_settings.login_image_path;
  serviceReadOnlyPaths =
    lib.optionals tlsEnabled [
      cfg.settings.tls_settings.cert_path
      cfg.settings.tls_settings.key_path
    ]
    ++ brandingReadOnlyPaths;
  needsLowPort =
    cfg.settings.app_settings.port < 1024
    || (redirectPort != null && redirectPort < 1024);

  stripNulls = lib.filterAttrsRecursive (_: v: v != null);
  renderedSettings = stripNulls {
    app_settings = cfg.settings.app_settings // {
      log_file =
        if cfg.settings.app_settings.log_file != null then
          toString cfg.settings.app_settings.log_file
        else
          null;
    };
    db_settings = {
      path = toString cfg.settings.db_settings.path;
    };
    embedding_provider = cfg.settings.embedding_provider;
    auth_settings = cfg.settings.auth_settings;
    tls_settings = {
      cert_path =
        if cfg.settings.tls_settings.cert_path != null then
          toString cfg.settings.tls_settings.cert_path
        else
          null;
      key_path =
        if cfg.settings.tls_settings.key_path != null then
          toString cfg.settings.tls_settings.key_path
        else
          null;
      redirect_http_port = redirectPort;
    };
    branding_settings = {
      logo_path =
        if cfg.settings.branding_settings.logo_path != null then
          toString cfg.settings.branding_settings.logo_path
        else
          null;
      login_image_path =
        if cfg.settings.branding_settings.login_image_path != null then
          toString cfg.settings.branding_settings.login_image_path
        else
          null;
    };
  };

  configFile = yamlFormat.generate "gulfi-config.yml" renderedSettings;
in
{
  options.services.gulfi = {
    enable = lib.mkEnableOption "Gulfi hybrid search server";

    package = lib.mkOption {
      type = lib.types.package;
      default = self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      defaultText = lib.literalExpression "gulfi.packages.\${pkgs.stdenv.hostPlatform.system}.default";
      description = "The Gulfi package to run.";
    };

    dataDir = lib.mkOption {
      type = lib.types.path;
      default = "/var/lib/gulfi";
      description = "State directory for Gulfi data.";
    };

    openFirewall = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Whether to open the configured Gulfi TCP port(s) in the firewall.";
    };

    environmentFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      example = "/run/secrets/gulfi.env";
      description = ''
        Optional systemd EnvironmentFile containing secrets such as
        `GULFI_AUTH_SETTINGS__PASSWORD`, `GULFI_AUTH_SETTINGS__API_TOKEN`,
        or `GULFI_EMBEDDING_PROVIDER__AUTH_TOKEN`.
      '';
    };

    settings = lib.mkOption {
      type = gulfiSettingsType;
      default = { };
      description = "Typed Gulfi configuration rendered to YAML.";
    };

    backup = {
      enable = lib.mkEnableOption "automated periodic online SQLite backups for Gulfi";

      interval = lib.mkOption {
        type = lib.types.str;
        default = "daily";
        example = "03:30";
        description = "Systemd OnCalendar schedule for running online SQLite backups.";
      };

      dir = lib.mkOption {
        type = lib.types.path;
        default = "/var/backups/gulfi";
        description = "Directory where timestamped SQLite backup snapshots are stored.";
      };

      keepDays = lib.mkOption {
        type = lib.types.nullOr lib.types.ints.positive;
        default = 14;
        description = "Delete backup snapshots older than this many days (null disables pruning).";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = (cfg.settings.tls_settings.cert_path == null) == (cfg.settings.tls_settings.key_path == null);
        message = "services.gulfi.settings.tls_settings.cert_path and key_path must either both be set or both be null.";
      }
      {
        assertion = redirectPort == null || tlsEnabled;
        message = "services.gulfi.settings.tls_settings.redirect_http_port requires both cert_path and key_path.";
      }
    ];

    systemd.services.gulfi = {
      description = "Gulfi hybrid search server";
      wantedBy = [ "multi-user.target" ];
      after = [ "network-online.target" ];
      wants = [ "network-online.target" ];

      serviceConfig = {
        ExecStart =
          "${lib.getExe cfg.package} --config ${configFile} serve"
          + lib.optionalString (cfg.settings.app_settings.log_file == null) " --no-log-file"
          + " --log-format ${cfg.settings.app_settings.log_format}";
        DynamicUser = true;
        StateDirectory = "gulfi";
        StateDirectoryMode = "0750";
        WorkingDirectory = cfg.dataDir;
        Restart = "on-failure";
        RestartSec = "5s";
        TimeoutStopSec = "15s";

        # Hardening
        NoNewPrivileges = true;
        PrivateTmp = true;
        PrivateDevices = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectControlGroups = true;
        RestrictNamespaces = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        LockPersonality = true;
        MemoryDenyWriteExecute = true;
        SystemCallArchitectures = "native";
        UMask = "0077";

        CapabilityBoundingSet = if needsLowPort then [ "CAP_NET_BIND_SERVICE" ] else "";
      }
      // lib.optionalAttrs needsLowPort {
        AmbientCapabilities = [ "CAP_NET_BIND_SERVICE" ];
      }
      // lib.optionalAttrs (cfg.environmentFile != null) {
        EnvironmentFile = cfg.environmentFile;
      }
      // lib.optionalAttrs (serviceReadOnlyPaths != [ ]) {
        ReadOnlyPaths = serviceReadOnlyPaths;
      };
    };

    networking.firewall.allowedTCPPorts = lib.mkIf cfg.openFirewall (
      [ cfg.settings.app_settings.port ] ++ lib.optional (redirectPort != null) redirectPort
    );

    systemd.tmpfiles.rules = lib.mkIf cfg.backup.enable [
      "d ${toString cfg.backup.dir} 0750 root root -"
    ];

    systemd.services.gulfi-backup = lib.mkIf cfg.backup.enable {
      description = "Online SQLite backup for Gulfi";
      after = [ "gulfi.service" ];

      path = [
        pkgs.coreutils
        pkgs.findutils
      ];

      script = ''
        set -euo pipefail
        timestamp="$(date -u +%Y%m%dT%H%M%SZ)"
        target="${toString cfg.backup.dir}/gulfi-$timestamp.db"
        ${lib.getExe cfg.package} \
          --config ${configFile} \
          --database-path ${lib.escapeShellArg (toString cfg.settings.db_settings.path)} \
          backup "$target"
      ''
      + lib.optionalString (cfg.backup.keepDays != null) ''
        find ${lib.escapeShellArg (toString cfg.backup.dir)} \
          -maxdepth 1 -type f -name 'gulfi-*.db' \
          -mtime +${toString cfg.backup.keepDays} -delete
      '';

      serviceConfig = {
        Type = "oneshot";
        NoNewPrivileges = true;
        PrivateTmp = true;
        PrivateDevices = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        ReadWritePaths = [
          cfg.dataDir
          cfg.backup.dir
        ];
        UMask = "0077";
      };
    };

    systemd.timers.gulfi-backup = lib.mkIf cfg.backup.enable {
      description = "Periodic online SQLite backup timer for Gulfi";
      wantedBy = [ "timers.target" ];
      timerConfig = {
        OnCalendar = cfg.backup.interval;
        Persistent = true;
        RandomizedDelaySec = "5m";
      };
    };
  };
}
