# Coming from Suwayomi or Mihon

Make a backup there (a `.tachibk` file; Suwayomi also makes them on its own). Stop tankobon, then:

```sh
podman run --rm -v ./data:/data -v ./backup.tachibk:/backup.tachibk:ro \
  ghcr.io/alneb/tankobon:latest import /backup.tachibk --dry-run
```

`--dry-run` only says what would happen; run it again without it to import. Outside a container it is
`tankobon import backup.tachibk --data ./data`.

**At the first start instead:** mount the folder with your backups read-only and name it in `TANKOBON_IMPORT_FROM`. The newest is
imported once; the file `imported-from` in the data folder says which. Delete that file to import again.

## What comes over

- The library, its categories, and for each chapter whether it is read or bookmarked, the page you were on, when you last read it
  and for how long.
- What tankobon already knows stays, and read on either side is read, so importing again is harmless.
- **Local series** are found by folder and file name. Use the same library folder, or the same names in a new one.
- **Online series** need their source's extension. The import lists those missing; install them in Browse › Extensions. If a
  source no longer exists, move the series to another one.

**Not imported:** chapters Suwayomi downloaded, trackers, and the settings of sources.
