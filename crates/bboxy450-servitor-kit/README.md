# bboxy450-servitor-kit

Start, build and check a servitor (a WASM program with one named job).

```
servitor kits                    the templates
servitor new clock game          write ./clock from the game template; never overwrites
servitor build clock             compile to .wasm, then check it
servitor check clock.wasm        refuse what no host could run, then play 60 frames
```

| Kit | Starts you with |
|---|---|
| `game` | steer with arrows, WASD or a held pointer to collect coins in 3D |
| `screen` | a phone screen: title bar, tappable list, a button; laid out from the reported size |
| `sim` | a fixed-step simulation: the same inputs give the same world bytes |
| `cad` | a parametric part: the design is a few numbers, sent out on a port |
| `worker` | no picture: takes jobs on one port, answers on another |

Open the artifact in a dedicated Singularity pane. Page Down and Page Up cycle
between its original size and compact and tall phones in both orientations.
The screen template shows the logical dimensions. Tap a row, rotate, and build
a compatible revision on the same live artifact to keep the count and selection.

Every template is one file written against `bboxy450-servitor`. A new crate carries its own
copy of that one-file crate, so it builds with no network and can be read and changed whole.

`check` refuses a cartridge by naming what is wrong: an import the host does not provide, an
import with the wrong type, no `frame`, no `memory`, half a state block, a trap in the first
frames. Feature `check` (default) needs the host, `bboxy450-wasm`; without it the crate is only
`files(name, kit)`.

License: bboxy450 Software License (see `LICENSE`).
