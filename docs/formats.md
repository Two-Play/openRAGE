# File types: what OpenRAGE can do with each

<!-- Written by `openrage formats --markdown`; do not edit. The table is in
crates/openrage-app/src/formats/table.rs. -->

Every file type of the games, by extension. The same kind of file has the same
name in every game. A file of any type can also be extracted and replaced as a
whole, with undo; that is not repeated here. The exceptions: scripts of GTA V
(they are stored encrypted, and a decrypted one is refused), files in the few
GTA V archives encrypted with AES, and in Red Dead Redemption 2 files outside
archives and those whose real name is not known, as the mod loader finds files
by name.

- **Shown as**: what the preview makes of it.
- **Export**: the formats it can be saved in.
- **Edit**: how its contents are changed in OpenRAGE itself. If the text or XML
  made from a file is longer than 4 MB, the window says so: export it, change it
  and import it again.
- **Import**: the formats its contents can be taken from again.
- **Support**: *full* (shown, and everything in it can be changed), *partial*
  (with the limit named), *view only*, or *bytes only*.

A PNG import also takes JPEG, TGA, BMP and WebP. Whether one particular file can
be written is only known when it is read; a file that cannot be written back
without loss is refused. Details and measurements are on the pages of the games:
[GTA IV](format-support-gta4.md), [GTA V](format-support-gta5.md),
[Red Dead Redemption 2](format-support-rdr2.md), [GTA VI](format-support-gta6.md).

| Extensions | Full | Partial | View only | Bytes only |
|---|---|---|---|---|
| GTA IV | 32 | 16 | 12 | 14 |
| GTA V | 34 | 22 | 12 | 14 |
| GTA V Enhanced | 34 | 22 | 12 | 14 |
| RDR2 | 25 | 16 | 12 | 12 |
| GTA VI | 12 | 28 | 30 | 15 |

## GTA IV

| Extension | Type | Shown as | Export | Edit | Import | Support | What is missing, and why |
|---|---|---|---|---|---|---|---|
| `.rpf` | Archive | opens like a folder | – | its parts | – | full |  |
| `.img` | Archive | opens like a folder | – | its parts | – | full |  |
| `.wtd` | Texture dictionary | textures | PNG, DDS, openFormats | its parts | PNG, DDS, openFormats | full |  |
| `.dds` | DDS texture | picture | PNG, DDS | – | – | view only | A single texture is replaced as a whole file. |
| `.png` `.jpg` `.jpeg` `.bmp` `.gif` `.tga` `.webp` `.ico` | Picture | picture | – | – | – | view only | Not a format of the game; other programs open and save it. |
| `.wdr` | Model | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes, and openFormats also new values of the shaders; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.wdd` | Model dictionary | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes, and openFormats also new values of the shaders; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.wft` | Fragment | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes, and openFormats also new values of the shaders; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.wpfl` | Particles | text | text | as text | text | full |  |
| `.wbn` | Collision | 3D | glTF, OBJ | – | glTF, OBJ | partial | An import replaces the whole shape by triangles, without its spheres, boxes and capsules. |
| `.wbd` | Collision dictionary | 3D | glTF, OBJ | – | glTF, OBJ | partial | An import replaces the whole shape by triangles, without its spheres, boxes and capsules. |
| `.tune` | Fragment settings | text | – | as text | – | full |  |
| `.wnv` | Navigation mesh | text | text | as text | text | partial | Vertices, flags and links can be changed; polygons cannot be added or removed, as other meshes number them. |
| `.nod` | Path nodes | text | text | as text | text | full |  |
| `.rrr` | Vehicle recording | text | text | as text | text | full |  |
| `.wpl` | Map placement | text | text | as text | text | full |  |
| `.ipl` | Map placement | text | – | as text | – | full |  |
| `.ide` | Object types | text | – | as text | – | full |  |
| `.zon` | Map zones | text | – | as text | – | full |  |
| `.meta` | Game settings (XML) | text | – | as text | – | full |  |
| `.xml` | XML | text | – | as text | – | full |  |
| `.json` | JSON | text | – | as text | – | full |  |
| `.cut` | Cutscene | text | – | as text | – | full |  |
| `.wad` | Animation dictionary | animations | text | as text | text | partial | A new animation needs the tracks of one that is there. |
| `.anim` | Animation dictionary | – | – | – | – | bytes only | Length, tracks and still values are known, but the moving values are streams of bits whose coding is not known. |
| `.art` | Euphoria character | – | – | – | – | bytes only | NaturalMotion's own library format, which is not read; only the bytes are shown. |
| (no extension) | Audio container | sounds | WAV | its parts | WAV | partial | Sounds can be replaced, not added or deleted. |
| `.dat11` `.dat12` `.dat15` `.dat16` | Audio data | text | text | as text | text | partial | Entries, names and values can be changed as text; most values are only numbers there, as their meaning is not known. |
| `.bik` | Bink video | video | – | – | – | view only | Bink has no open encoder, so a video can only be replaced by another Bink file. |
| `.cli` | Replay clip | – | – | – | – | bytes only | A recording of the game's own memory, frame by frame, which only the game can play. |
| `.tag` | Replay clip preview | picture | PNG | – | PNG | partial | Replace… takes any picture and writes it as the JPEG picture the game expects. |
| `.sco` | Script | disassembly | – | – | – | view only | The instructions can be read, but there is no way to compile a changed script. |
| `.sc` | Script source | text | – | as text | – | full |  |
| `.rbs` | Vehicle setup script | text | text | as text | text | full |  |
| `.gxt` | Text table | text | text | as text | text | full |  |
| `.whm` | Web page | text | text | as text | text | partial | Written as HTML; texts, links, colours, sizes and names of pictures can be changed, tags cannot be added or removed. |
| `.fxc` | Shader | – | – | – | – | bytes only | Compiled graphics programs: they can only be replaced as a whole file. |
| `.sps` | Shader preset | text | – | as text | – | full |  |
| `.dcl` | Vertex layout | text | – | as text | – | full |  |
| `.cmb` `.ped` | Decision settings | text | – | as text | – | full |  |
| `.srl` | Streaming list | text | text | as text | text | full |  |
| `.wbs` | Facial shapes | text | text | as text | text | full |  |
| `.dat` | Data | text | – | as text | – | partial | Files that are text can be edited. Those of speech (speech.dat) have no header or table that says where an entry starts, so only their bytes are shown. |
| `.csv` | Table (CSV) | text | – | as text | – | full |  |
| `.xls` | Spreadsheet | – | – | – | – | bytes only | An Excel workbook: extract it, change it with a spreadsheet program and put it back with Replace…. |
| `.list` | List | text | – | as text | – | full |  |
| `.txt` | Text | text | – | as text | – | full |  |
| `.log` | Log | text | – | as text | – | full |  |
| `.ini` | Settings | text | – | as text | – | full |  |
| `.cfg` | Controls | text | text | as text | text | partial | Lines can be changed, but not added, removed or moved. |
| `.vdf` | Steam install script | text | – | as text | – | full |  |
| `.lua` `.cs` | Script source | text | – | as text | – | full |  |
| `.exe` | Program | picture | – | – | – | view only | Its icon, if it has one, is shown; program code is never changed. |
| `.dll` | Program library | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.asi` | ASI mod | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.pdf` | PDF document | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |
| `.rgl` | Launcher licence | – | – | – | – | bytes only | An encrypted file of Rockstar's launcher, which only that program reads. |
| `.oiv` | Mod package | – | – | – | – | bytes only | Installed, and made from changes, in the window or with `openrage oiv`. |
| `.orp` | OpenRAGE plugin | – | – | – | – | bytes only | Installed from the window or with `openrage plugin`. |
| `.zip` `.7z` `.rar` | Compressed folder | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |

## GTA V

| Extension | Type | Shown as | Export | Edit | Import | Support | What is missing, and why |
|---|---|---|---|---|---|---|---|
| `.rpf` | Archive | opens like a folder | – | its parts | – | full |  |
| `.ytd` | Texture dictionary | textures | PNG, DDS, openFormats | its parts | PNG, DDS, openFormats | full |  |
| `.dds` | DDS texture | picture | PNG, DDS | – | – | view only | A single texture is replaced as a whole file. |
| `.png` `.jpg` `.jpeg` `.bmp` `.gif` `.tga` `.webp` `.ico` | Picture | picture | – | – | – | view only | Not a format of the game; other programs open and save it. |
| `.ydr` | Model | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.ydd` | Model dictionary | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.yft` | Fragment | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.yld` | Cloth | XML | XML | as XML | XML | partial | The numbers of vertices, weights and edges can be changed; none can be added or removed, and the bounds are not shown. |
| `.ypt` | Particles | 3D | PNG, DDS, glTF, text | its parts | PNG, DDS, text | partial | Its textures and the values of its curves can be changed; curves keep their number of points, effects cannot be copied, and the models are only shown. |
| `.ybn` | Collision | 3D | glTF, OBJ, XML | – | glTF, OBJ, XML | partial | An OBJ or glTF replaces the whole shape by triangles; the XML keeps boxes, spheres, capsules and cylinders. |
| `.ybd` | Collision dictionary | 3D | XML, glTF, OBJ | as XML | XML | partial | The materials of simple shapes can be changed as XML; sizes and meshes cannot, as other values of the file depend on them. One file left over from an older version of the game is not read. |
| `.ynv` | Navigation mesh | 3D | XML, glTF | as XML | XML | partial | Values can be changed as XML; polygons cannot be added or removed, as other meshes number them. |
| `.ynd` | Path nodes | 3D | XML, glTF | as XML | XML | full |  |
| `.yvr` | Vehicle recording | 3D | XML, glTF | as XML | XML | full |  |
| `.ywr` | Waypoint recording | 3D | XML, glTF | as XML | XML | full |  |
| `.ymap` | Map placement | XML | XML | as XML | XML | full |  |
| `.ipl` | Map placement | text | – | as text | – | full |  |
| `.ide` | Object types | text | – | as text | – | full |  |
| `.ytyp` | Object types | XML | XML | as XML | XML | full |  |
| `.ypl` | Unnamed data | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.ymt` `.pso` | Metadata | XML | XML | as XML | XML | full |  |
| `.ymf` | Manifest | XML | XML | as XML | XML | full |  |
| `.meta` | Game settings (XML) | text | – | as text | – | full |  |
| `.xml` | XML | text | – | as text | – | full |  |
| `.json` | JSON | text | – | as text | – | full |  |
| `.ugc` | Mission data (JSON) | text | – | as text | – | full |  |
| `.patch` | Data patch | text | – | as text | – | full |  |
| `.cut` | Cutscene | XML | XML | as XML | XML | full |  |
| `.ycd` | Clip dictionary | animations | XML | as XML | XML | partial | Frames and timing can be changed as XML; clips and tracks cannot be added or removed. |
| `.ypdb` | Pose matcher | XML | XML | as XML | XML | full |  |
| `.yed` | Expressions | XML | XML | as XML | XML | partial | Constants, springs and weights can be changed; steps and tracks stay, as it is not known how the signature of an expression is made. |
| `.yfd` | Animation filters | XML | XML | as XML | XML | full |  |
| `.mrf` | Animation network | XML | XML | as XML | XML | partial | Weights, rates, conditions, curves and names of clips can be changed; nodes and transitions stay. |
| `.awc` | Audio container | sounds | WAV, openFormats | its parts | WAV, openFormats | partial | Streamed audio (music, radio) has only the WAV export, and only channels stored as ADPCM can be replaced. |
| `.wav` | WAV sound | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |
| `.oac` | openFormats audio | text | – | as text | – | full |  |
| `.rel` `.dat4` `.dat10` `.dat15` `.dat54` `.dat149` `.dat150` `.dat151` | Audio data | XML | XML | as XML | XML | partial | Entries can be changed and added, but not removed; many values have no name yet, and speech lines without a type are only bytes in the XML. |
| `.nametable` | Name table | text | text | as text | text | full |  |
| `.bik` | Bink video | video | – | – | – | view only | Bink has no open encoder, so a video can only be replaced by another Bink file. |
| `.gfx` | Scaleform movie | list of contents | SWF | – | SWF | partial | Changed as an SWF file in a Flash program; there is no editor for it here. |
| `.ysc` | Script | disassembly | – | – | – | view only | The instructions can be read, but not compiled again; scripts are encrypted, and a decrypted one is refused as a replacement. |
| `.gxt2` | Text table | text | text | as text | text | full |  |
| `.fxc` | Shader | – | – | – | – | bytes only | Compiled graphics programs: they can only be replaced as a whole file. |
| `.sps` | Shader preset | text | – | as text | – | full |  |
| `.srl` | Streaming list | text | text | as text | text | full |  |
| `.dat` | Data | text | – | as text | – | partial | Files that are text can be edited; of the others only the bytes are shown. |
| (no extension) | Unnamed data | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.csv` | Table (CSV) | text | – | as text | – | full |  |
| `.list` | List | text | – | as text | – | full |  |
| `.txt` | Text | text | – | as text | – | full |  |
| `.log` | Log | text | – | as text | – | full |  |
| `.ini` | Settings | text | – | as text | – | full |  |
| `.cfg` | Settings | text | – | as text | – | full |  |
| `.vdf` | Steam install script | text | – | as text | – | full |  |
| `.lua` `.cs` | Script source | text | – | as text | – | full |  |
| `.exe` | Program | picture | – | – | – | view only | Its icon, if it has one, is shown; program code is never changed. |
| `.dll` | Program library | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.asi` | ASI mod | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.rgl` | Launcher licence | – | – | – | – | bytes only | An encrypted file of Rockstar's launcher, which only that program reads. |
| `.cache` `.sys` | Cache | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.oiv` | Mod package | – | – | – | – | bytes only | Installed, and made from changes, in the window or with `openrage oiv`. |
| `.orp` | OpenRAGE plugin | – | – | – | – | bytes only | Installed from the window or with `openrage plugin`. |
| `.zip` `.7z` `.rar` | Compressed folder | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |

## GTA V Enhanced

| Extension | Type | Shown as | Export | Edit | Import | Support | What is missing, and why |
|---|---|---|---|---|---|---|---|
| `.rpf` | Archive | opens like a folder | – | its parts | – | full |  |
| `.ytd` | Texture dictionary | textures | PNG, DDS, openFormats | its parts | PNG, DDS, openFormats | full |  |
| `.dds` | DDS texture | picture | PNG, DDS | – | – | view only | A single texture is replaced as a whole file. |
| `.png` `.jpg` `.jpeg` `.bmp` `.gif` `.tga` `.webp` `.ico` | Picture | picture | – | – | – | view only | Not a format of the game; other programs open and save it. |
| `.ydr` | Model | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.ydd` | Model dictionary | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.yft` | Fragment | 3D | glTF, OBJ, openFormats | its parts | glTF, OBJ, openFormats | partial | An import gives new meshes; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it. |
| `.yld` | Cloth | XML | XML | as XML | XML | partial | The numbers of vertices, weights and edges can be changed; none can be added or removed, and the bounds are not shown. |
| `.ypt` | Particles | 3D | PNG, DDS, glTF, text | its parts | PNG, DDS, text | partial | Its textures and the values of its curves can be changed; curves keep their number of points, effects cannot be copied, and the models are only shown. |
| `.ybn` | Collision | 3D | glTF, OBJ, XML | – | glTF, OBJ, XML | partial | An OBJ or glTF replaces the whole shape by triangles; the XML keeps boxes, spheres, capsules and cylinders. |
| `.ybd` | Collision dictionary | 3D | XML, glTF, OBJ | as XML | XML | partial | The materials of simple shapes can be changed as XML; sizes and meshes cannot, as other values of the file depend on them. One file left over from an older version of the game is not read. |
| `.ynv` | Navigation mesh | 3D | XML, glTF | as XML | XML | partial | Values can be changed as XML; polygons cannot be added or removed, as other meshes number them. |
| `.ynd` | Path nodes | 3D | XML, glTF | as XML | XML | full |  |
| `.yvr` | Vehicle recording | 3D | XML, glTF | as XML | XML | full |  |
| `.ywr` | Waypoint recording | 3D | XML, glTF | as XML | XML | full |  |
| `.ymap` | Map placement | XML | XML | as XML | XML | full |  |
| `.ipl` | Map placement | text | – | as text | – | full |  |
| `.ide` | Object types | text | – | as text | – | full |  |
| `.ytyp` | Object types | XML | XML | as XML | XML | full |  |
| `.ypl` | Unnamed data | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.ymt` `.pso` | Metadata | XML | XML | as XML | XML | full |  |
| `.ymf` | Manifest | XML | XML | as XML | XML | full |  |
| `.meta` | Game settings (XML) | text | – | as text | – | full |  |
| `.xml` | XML | text | – | as text | – | full |  |
| `.json` | JSON | text | – | as text | – | full |  |
| `.ugc` | Mission data (JSON) | text | – | as text | – | full |  |
| `.patch` | Data patch | text | – | as text | – | full |  |
| `.cut` | Cutscene | XML | XML | as XML | XML | full |  |
| `.ycd` | Clip dictionary | animations | XML | as XML | XML | partial | Frames and timing can be changed as XML; clips and tracks cannot be added or removed. |
| `.ypdb` | Pose matcher | XML | XML | as XML | XML | full |  |
| `.yed` | Expressions | XML | XML | as XML | XML | partial | Constants, springs and weights can be changed; steps and tracks stay, as it is not known how the signature of an expression is made. |
| `.yfd` | Animation filters | XML | XML | as XML | XML | full |  |
| `.mrf` | Animation network | XML | XML | as XML | XML | partial | Weights, rates, conditions, curves and names of clips can be changed; nodes and transitions stay. |
| `.awc` | Audio container | sounds | WAV, openFormats | its parts | WAV, openFormats | partial | Streamed audio (music, radio) has only the WAV export, and only channels stored as ADPCM can be replaced. |
| `.wav` | WAV sound | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |
| `.oac` | openFormats audio | text | – | as text | – | full |  |
| `.rel` `.dat4` `.dat10` `.dat15` `.dat54` `.dat149` `.dat150` `.dat151` | Audio data | XML | XML | as XML | XML | partial | Entries can be changed and added, but not removed; many values have no name yet, and speech lines without a type are only bytes in the XML. |
| `.nametable` | Name table | text | text | as text | text | full |  |
| `.bik` | Bink video | video | – | – | – | view only | Bink has no open encoder, so a video can only be replaced by another Bink file. |
| `.gfx` | Scaleform movie | list of contents | SWF | – | SWF | partial | Changed as an SWF file in a Flash program; there is no editor for it here. |
| `.ysc` | Script | disassembly | – | – | – | view only | The instructions can be read, but not compiled again; scripts are encrypted, and a decrypted one is refused as a replacement. |
| `.gxt2` | Text table | text | text | as text | text | full |  |
| `.fxc` | Shader | – | – | – | – | bytes only | Compiled graphics programs: they can only be replaced as a whole file. |
| `.sps` | Shader preset | text | – | as text | – | full |  |
| `.srl` | Streaming list | text | text | as text | text | full |  |
| `.dat` | Data | text | – | as text | – | partial | Files that are text can be edited; of the others only the bytes are shown. |
| (no extension) | Unnamed data | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.csv` | Table (CSV) | text | – | as text | – | full |  |
| `.list` | List | text | – | as text | – | full |  |
| `.txt` | Text | text | – | as text | – | full |  |
| `.log` | Log | text | – | as text | – | full |  |
| `.ini` | Settings | text | – | as text | – | full |  |
| `.cfg` | Settings | text | – | as text | – | full |  |
| `.vdf` | Steam install script | text | – | as text | – | full |  |
| `.lua` `.cs` | Script source | text | – | as text | – | full |  |
| `.exe` | Program | picture | – | – | – | view only | Its icon, if it has one, is shown; program code is never changed. |
| `.dll` | Program library | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.asi` | ASI mod | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.rgl` | Launcher licence | – | – | – | – | bytes only | An encrypted file of Rockstar's launcher, which only that program reads. |
| `.cache` `.sys` | Cache | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.oiv` | Mod package | – | – | – | – | bytes only | Installed, and made from changes, in the window or with `openrage oiv`. |
| `.orp` | OpenRAGE plugin | – | – | – | – | bytes only | Installed from the window or with `openrage plugin`. |
| `.zip` `.7z` `.rar` | Compressed folder | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |

## RDR2

| Extension | Type | Shown as | Export | Edit | Import | Support | What is missing, and why |
|---|---|---|---|---|---|---|---|
| `.rpf` | Archive | opens like a folder | – | its parts | – | full |  |
| `.ytd` | Texture dictionary | textures | PNG, DDS | its parts | PNG, DDS | full |  |
| `.dds` | DDS texture | picture | PNG, DDS | – | – | view only | A single texture is replaced as a whole file. |
| `.png` `.jpg` `.jpeg` `.bmp` `.gif` `.tga` `.webp` `.ico` | Picture | picture | – | – | – | view only | Not a format of the game; other programs open and save it. |
| `.ydr` | Model | 3D | glTF, OBJ, XML | its parts | glTF, OBJ, XML | partial | An OBJ or glTF gives new meshes, the XML a whole new model; textures inside can be replaced and renamed, not added. |
| `.ydd` | Model dictionary | 3D | glTF, OBJ, XML | its parts | glTF, OBJ, XML | partial | An OBJ or glTF gives one model new meshes, the XML writes all of them; textures inside can be replaced and renamed, not added. |
| `.yft` | Fragment | 3D | glTF, OBJ, XML | its parts | glTF, OBJ, XML | partial | Only the main model is written; physics, cloth and parts with meshes of their own stay. |
| `.yld` | Cloth | XML | XML | as XML | XML | partial | The numbers of vertices, weights and edges can be changed; none can be added or removed, and the bounds are not shown. |
| `.ypt` | Particles | list of contents | text | its parts | text | partial | Effects can be copied and the values of their curves changed; its textures are of a layout that is not read. The path of these files is not known, so the mod loader cannot find them: changes only go into the game's own files. |
| `.ybn` | Collision | 3D | glTF, OBJ, XML | – | glTF, OBJ, XML | partial | An OBJ or glTF replaces the whole shape by triangles; the XML also writes layers and simple shapes. |
| `.ynv` | Navigation mesh | 3D | XML, glTF | as XML | XML | partial | Values can be changed; polygons cannot be added or removed, as it is not known well enough how the game sorts them. |
| `.yvr` | Vehicle recording | 3D | XML, glTF | as XML | XML | full |  |
| `.ywr` | Waypoint recording | 3D | XML, glTF | as XML | XML | full |  |
| `.ymap` | Map placement | XML | XML | as XML | XML | full |  |
| `.ytyp` | Object types | XML | XML | as XML | XML | full |  |
| `.ych` | Occlusion data | XML | XML | as XML | XML | full |  |
| `.ymt` `.pso` | Metadata | XML | XML | as XML | XML | full |  |
| `.ymf` | Manifest | XML | XML | as XML | XML | full |  |
| `.meta` | Game settings (XML) | text | – | as text | – | full |  |
| `.xml` | XML | text | – | as text | – | full |  |
| `.json` | JSON | text | – | as text | – | full |  |
| `.ycd` | Clip dictionary | animations | XML | as XML | XML | partial | Frames and timing can be changed as XML; tags and tracks stay those of the file. Refused are single values and another number of frames where a curve can only be read at every 64th frame, rotations whose squares do not add up to 1, and changes too small to be stored. |
| `.yad` | Animation dictionary | animations | XML | as XML | XML | partial | Frames and timing can be changed as XML; tags and tracks stay those of the file. Refused are single values and another number of frames where a curve can only be read at every 64th frame, rotations whose squares do not add up to 1, and changes too small to be stored. |
| `.ypm` | Motion dictionary | – | – | – | – | bytes only | A graph of calculation nodes whose fields are not understood, so only the bytes are shown. |
| `.ypmd` | Pose matcher | XML | XML | as XML | XML | partial | Samples can be changed, added and removed; the points of a pose stay, as the file has a hash of them that nobody knows how to calculate. |
| `.yas` | Animation scene | XML | XML | as XML | XML | partial | The path of most of these files is not known, so the mod loader cannot find them: their changes only go into the game's own files. |
| `.yed` | Expressions | XML | XML | as XML | XML | partial | Constants, springs and weights can be changed; steps and tracks stay, as it is not known how the signature of an expression is made. A few files have steps of an unknown size and are refused. |
| `.yfd` | Animation filters | XML | XML | as XML | XML | full |  |
| `.mrf` | Animation network | XML | XML | as XML | XML | partial | Weights, rates, durations, conditions and names of clips can be changed; nodes and links stay, and the few files that are not fully understood are refused. |
| `.awc` | Audio container | sounds | WAV | its parts | WAV | partial | Sounds can be replaced, not added; streamed audio (music, long speech) is only played. The path of these files is not known, so the mod loader cannot find them: changes only go into the game's own files. |
| `.bik` | Bink video | video | – | – | – | view only | Bink has no open encoder, so a video can only be replaced by another Bink file. |
| `.bk2` | Bink video | video | – | – | – | view only | Bink has no open encoder, so a video can only be replaced by another Bink file. |
| `.gfx` | Scaleform movie | list of contents | SWF | – | SWF | partial | Changed as an SWF file in a Flash program; there is no editor for it here. |
| `.yldb` | Text table | text | text | as text | text | full |  |
| `.fxdb` | Shader | – | – | – | – | bytes only | Compiled graphics programs: they can only be replaced as a whole file. |
| `.sps` | Shader preset | text | – | as text | – | full |  |
| `.dat` | Data | text | – | as text | – | partial | Files that are text can be edited; of the others only the bytes are shown. |
| (no extension) | Unnamed data | – | – | – | – | bytes only | Files of a known type are recognised by their contents and listed with its extension; the contents of these are of no known type, so only their bytes are shown. |
| `.csv` | Table (CSV) | text | – | as text | – | full |  |
| `.txt` | Text | text | – | as text | – | full |  |
| `.log` | Log | text | – | as text | – | full |  |
| `.ini` | Settings | text | – | as text | – | full |  |
| `.cfg` | Settings | text | – | as text | – | full |  |
| `.vdf` | Steam install script | text | – | as text | – | full |  |
| `.lua` `.cs` | Script source | text | – | as text | – | full |  |
| `.exe` | Program | picture | – | – | – | view only | Its icon, if it has one, is shown; program code is never changed. |
| `.dll` | Program library | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.asi` | ASI mod | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.rgl` | Launcher licence | – | – | – | – | bytes only | An encrypted file of Rockstar's launcher, which only that program reads. |
| `.clip` | XML | text | – | as text | – | full |  |
| `.rphs` | Unnamed data | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.oiv` | Mod package | – | – | – | – | bytes only | The format has no packages for this game. |
| `.orp` | OpenRAGE plugin | – | – | – | – | bytes only | Installed from the window or with `openrage plugin`. |
| `.zip` `.7z` `.rar` | Compressed folder | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |

## GTA VI

| Extension | Type | Shown as | Export | Edit | Import | Support | What is missing, and why |
|---|---|---|---|---|---|---|---|
| `.rpf` | Archive | opens like a folder | – | its parts | – | full |  |
| `.#td` | Texture dictionary | textures | PNG, DDS | its parts | PNG, DDS | partial | A texture can be replaced by one of the same size, format and mip levels; none can be added, removed or renamed. |
| `.ttpf` | Texture pool | opens like a folder | – | its parts | – | partial | Its textures are exported and replaced one by one in the opened pool; the tables of the pool are not fully known, so it is not written anew. |
| `.dds` | DDS texture | picture | PNG, DDS | – | – | view only | A single texture is replaced as a whole file. |
| `.png` `.jpg` `.jpeg` `.bmp` `.gif` `.tga` `.webp` `.ico` | Picture | picture | – | – | – | view only | Not a format of the game; other programs open and save it. |
| `.#dr` | Model | 3D | glTF, OBJ | its parts | OBJ | partial | An import moves the vertices of the most detailed level; their number and the triangles have to stay. Materials change within the size the model has. |
| `.#dd` | Model dictionary | 3D | glTF, OBJ | its parts | OBJ | partial | An import moves the vertices of the most detailed level; their number and the triangles have to stay. Materials change within the size the model has. |
| `.#ft` | Fragment | 3D | glTF, OBJ | its parts | OBJ | partial | An import moves the vertices of the most detailed level; their number and the triangles have to stay. Materials change within the size the model has. |
| `.#bdr` `.#bft` `.#bdd` | Ray-tracing structure | 3D | – | – | – | view only | Shown is the model it belongs to, which can be exported; the tree itself is not read. |
| `.#vert` | Vertex data | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#tsl` | Tangent-space data | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#kit` | Model kit | XML | XML | as XML | XML | partial | Values, texts and most lists can be changed; the few files of other layouts are read only. |
| `.#pt` | Particles | list of contents | text | as text | text | partial | The values of its curves can be changed; curves keep their number of points and effects cannot be copied. Its textures and models are in other files and not shown. |
| `.#bn` | Collision | 3D | glTF, OBJ, XML | – | XML | partial | Triangle meshes can be changed as XML, faces added and removed; the number of bounds and simple shapes that stand alone stay as they are. |
| `.#nv` | Navigation mesh | 3D | glTF | – | – | view only | The mesh is shown; it is not written. |
| `.#sp` | Navigation points | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#cov` | Cover points | XML | XML | as XML | XML | partial | Values, texts and most lists can be changed; the few files of other layouts are read only. |
| `.#map` | Map placement | XML | XML | as XML | XML | partial | Values, texts and most lists can be changed; the few files of other layouts are read only. |
| `.#typ` | Object types | XML | XML | as XML | XML | partial | Values, texts and most lists can be changed; the few files of other layouts are read only. |
| `.#hdat` | Height data | picture | text | as text | text | partial | The heights and the two corners can be changed as text; holes in a row and other sizes are not possible. |
| `.#msk` | Mask tile | picture | text | as text | text | partial | The values can be changed as text, but not the size; what they mean is not known. |
| `.mhiu` | Height map | picture | text | – | – | view only | Shown as a picture and listed; it is not written, as a word in its header looks like a checksum and is not understood. |
| `.#mt` `.#fc` `.#lfc` `.psin` | Metadata | XML | XML | as XML | XML | partial | Values, texts and most lists can be changed; the few files of other layouts are read only. |
| `.meta` | Game settings (XML) | text | – | as text | – | full |  |
| `.xml` | XML | text | – | as text | – | full |  |
| `.json` | JSON | text | – | as text | – | full |  |
| `.#cd` | Clip dictionary | animations | XML | as XML | XML | partial | Frames and timing can be changed as XML; tags and tracks stay those of the file. Refused are rotations whose squares do not add up to 1, changes too small to be stored, and animations that get too large for their blocks: values within the range a track already has, or fewer frames, avoid that. |
| `.#ad` | Animation dictionary | animations | XML | as XML | XML | partial | Frames and timing can be changed as XML; tags and tracks stay those of the file. Refused are rotations whose squares do not add up to 1, changes too small to be stored, and animations that get too large for their blocks: values within the range a track already has, or fewer frames, avoid that. |
| `.#pm` | Motion dictionary | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#mmd` | Motion matchers | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#pmd` | Pose matcher | – | – | – | – | bytes only | The game has only one or two files of this type, too few to work out how they are laid out. |
| `.#as` | Animation scene | XML | XML | as XML | XML | partial | Values, texts and most lists can be changed; the few files of other layouts are read only. |
| `.#ascd` | Animation scene data | XML | XML | as XML | XML | partial | Values, texts and most lists can be changed; the few files of other layouts are read only. |
| `.#fd` | Animation filters | list of contents | text | as text | text | partial | Tracks and weights can be changed as text, and tracks added and removed; filters cannot be added. |
| `.mrf` | Animation network | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#rd` | Rigs | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#jd` | Joint limits | text | text | as text | text | partial | The angles can be changed as text; sets and joints cannot be added. |
| `.#sm` | Secondary motion | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#smam` | Secondary motion list | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#fid` | Facial identity | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#cps` | Compute scheme | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.#cg` `.#cgc` | Compute graph | list of contents | text | – | – | view only | What it holds is listed; it is not understood well enough to be written. |
| `.awc` | Audio container | sounds | WAV | its parts | WAV | partial | Sounds can be replaced, not added or deleted; streamed audio and containers with a table that is not understood (one in twelve) are only played. |
| `.bk2` | Bink video | video | – | – | – | view only | Bink has no open encoder, so a video can only be replaced by another Bink file. |
| `.gfx` | Scaleform movie | list of contents | SWF | – | SWF | partial | Changed as an SWF file in a Flash program; there is no editor for it here. |
| `.#script` | Script | list of contents | text | – | – | view only | Its sizes and texts are listed; the instructions are not understood. |
| `.#ldb` `.#ldbmt` | Text table | XML | XML | as XML | XML | partial | Texts can be changed as XML; labels cannot be added. |
| `.sps1` | Shader presets | – | – | – | – | bytes only | OpenRAGE does not read this file type yet, so only its bytes are shown. |
| `.dat` | Data | text | – | as text | – | partial | Files that are text can be edited; of the others only the bytes are shown. |
| (no extension) | Unnamed data | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.bin` | Unnamed data | – | – | – | – | bytes only | How these files are laid out is not known yet, so only their bytes are shown. |
| `.#datb` `.#asd` | Unnamed data | – | – | – | – | bytes only | The game has only one or two files of this type, too few to work out how they are laid out. |
| `.csv` | Table (CSV) | text | – | as text | – | full |  |
| `.txt` | Text | text | – | as text | – | full |  |
| `.log` | Log | text | – | as text | – | full |  |
| `.ini` | Settings | text | – | as text | – | full |  |
| `.cfg` | Settings | text | – | as text | – | full |  |
| `.config` | Settings | text | – | as text | – | full |  |
| `.lua` `.cs` | Script source | text | – | as text | – | full |  |
| `.exe` | Program | picture | – | – | – | view only | Its icon, if it has one, is shown; program code is never changed. |
| `.dll` | Program library | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.asi` | ASI mod | – | – | – | – | bytes only | Program code is neither shown nor changed. |
| `.xvd` | Console disk image | – | – | – | – | bytes only | Belongs to the console's system, not to the game's data. |
| `.pri` | App resource index | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |
| `.oiv` | Mod package | – | – | – | – | bytes only | The format has no packages for this game. |
| `.orp` | OpenRAGE plugin | – | – | – | – | bytes only | Installed from the window or with `openrage plugin`. |
| `.zip` `.7z` `.rar` | Compressed folder | – | – | – | – | bytes only | Not a format of the game; other programs open and save it. |
