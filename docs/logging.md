# The log file

The explorer (`openrage-gui`) keeps a log. It is the first thing to look at, and to attach, when something goes
wrong: an error in the status bar is gone with the next message, and a crash leaves nothing on screen.

**Help → Open log** opens the file, **Help → Show log folder** shows its folder in the file manager.

| System  | Folder                                                          |
|---------|-----------------------------------------------------------------|
| Linux   | `~/.local/state/openrage/logs` (`$XDG_STATE_HOME/openrage/logs`) |
| Flatpak | `~/.var/app/<app id>/.local/state/openrage/logs`                |
| Windows | `%LOCALAPPDATA%\openrage\logs`                                  |
| macOS   | `~/Library/Caches/openrage/logs`                                |

`openrage.log` is the current log. When it reaches 1 MiB it becomes `openrage.old.log` (replacing the one
before) and a new file is begun, so the logs never take more than about 2 MiB.

## What is in it

```
2026-12-04 18:03:11.042Z INFO  openrage_gui::logging: OpenRAGE 0.7.0 started (linux x86_64)
2026-12-04 18:03:11.398Z INFO  openrage_gui: Game folder: /games/GTA V (GTA V), GTA V keys loaded
2026-12-04 18:03:14.910Z ERROR openrage_gui::util: Cannot open /games/GTA V/update/update.rpf: ...
```

Each entry has the time (UTC), the level, where in the code it comes from and the message:

- the start: version, system, game folder and kind of game, the graphics adapter once a model is drawn;
- every error shown in the status bar, failed background jobs (indexing, extracting, exporting, undo) and files
  the preview could not read;
- warnings of the libraries OpenRAGE uses (graphics, sound, window system);
- a crash (panic): the thread, the place in the code, the message and a backtrace.

Paths of files and folders are logged, so look through a log before posting it publicly if they say more than
you like. File contents and keys (`gtav.keys`, `magic.dat` and the other key files) are never logged.

## More detail

The environment variable `OPENRAGE_LOG` sets the level: `error`, `warn`, `info` (the default), `debug`,
`trace`, or `off` for no log at all. Started from a terminal, the explorer also writes the log to stderr.

The command line tool `openrage` has no log file; it reports on the terminal.
