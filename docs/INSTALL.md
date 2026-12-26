# Installing

    podman build -t tankobon .
    podman run -d --name tankobon -p 127.0.0.1:4567:4567 \
      -v ./data:/data -v ./library:/library tankobon

It runs as user 1000, which must own both folders. The root file system can be read-only; give it a `/tmp`.

| Path | Holds |
|---|---|
| `/data` | the index (`tankobon.db`), extensions, caches |
| `/library` | the series folders ([LAYOUT.md](LAYOUT.md)): the part to back up first |
| `/raw` | optional, read-only: raw volumes for Prepare. Add `-v /path/to/raw:/raw:ro -e TANKOBON_RAW=/raw` |

As started above there is no sign-in: anyone who reaches the address can do everything. To put it behind a proxy, give the command
yourself ([AUTH.md](AUTH.md)):

    podman run ... tankobon serve --listen 0.0.0.0:4567 --auth proxy --trusted-proxy 10.0.0.2/32

Other settings: `TANKOBON_EXTENSION_REPOS` (repository addresses to start with, comma-separated) and `TANKOBON_FLARESOLVERR`,
`TANKOBON_IGNORE` (folders in the library that are not series, comma-separated) and `TANKOBON_IMPORT_FROM` (a folder of
backups: the newest is imported at the first start).

To bring an existing library over, stop the server and run the import with the same `/data` ([IMPORT.md](IMPORT.md)):

    podman run --rm -v ./data:/data -v ./backup.tachibk:/backup.tachibk:ro tankobon import /backup.tachibk --dry-run

`tankobon health` asks a running server whether it answers; the image's health check uses it.
