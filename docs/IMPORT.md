# Coming from Suwayomi or Mihon

Make a backup there (Settings, Backup; a `.tachibk` file), then:

```sh
tankobon import backup.tachibk --data ./data --dry-run   # says what it would do
tankobon import backup.tachibk --data ./data
```

Or let the first start do it: `TANKOBON_IMPORT_FROM` names a folder of backups, such as Suwayomi's `backups/`, mounted
read-only. The newest is imported once; `imported-from` in the data folder says which. Delete that file to import again.

- **What comes over:** the library, categories, and for each chapter whether it is read or bookmarked, the page, when you last read
  it and for how long.
- **Nothing is taken away.** What tankobon already knows stays; read on either side is read. Importing again is harmless.
- **Local series** are known by their folder and file names, so they need the same names in tankobon's library folder. The order does
  not matter: import first or put the folders there first.
- **Online series** need their source's extension. The import lists the ones that are missing; install them in Browse, Extensions.
  A source that no longer exists stays readable for what is on disk, and the series can be moved to another source.
- **Not yet:** the chapters Suwayomi downloaded, trackers, and the settings of sources.
