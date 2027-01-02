//! The table itself: the kinds of files, then a row for the extensions each game has them under.

use super::Format::{Dds, Gltf, Obj, OpenFormats, Png, Swf, Text, Wav, Xml};
use super::{Category, Edit, Format, Games, Kind, Preview, Row};

const GTA4: Games = Games::GTA4;
const GTA5: Games = Games::GTA5;
const RDR2: Games = Games::RDR2;
const GTA6: Games = Games::GTA6;
const NEWER: Games = GTA5.and(RDR2);
const ALL: Games = Games::ALL;

const fn kind(name: &'static str, category: Category, meaning: &'static str) -> Kind {
    Kind { name, meaning, category }
}

static ARCHIVE: Kind = kind("Archive", Category::Archive, "An archive that holds files; opens like a folder");
static TEXTURES: Kind = kind("Texture dictionary", Category::Texture, "A set of textures that models and maps use");
static TEXTURE_POOL: Kind =
    kind("Texture pool", Category::Texture, "The textures that many models of an area share, streamed as needed");
static TEXTURE_FILE: Kind = kind("DDS texture", Category::Image, "A single texture as a file of its own");
static PICTURE: Kind = kind("Picture", Category::Image, "An ordinary picture");
static MODEL: Kind = kind("Model", Category::Model, "A 3D model");
static MODELS: Kind = kind("Model dictionary", Category::Model, "Several 3D models stored together");
static FRAGMENT: Kind =
    kind("Fragment", Category::Fragment, "A 3D model that can have moving or breakable parts, such as a vehicle");
static RAY_TRACING: Kind =
    kind("Ray-tracing structure", Category::Model, "The search tree over a model's triangles that ray tracing uses");
static VERTICES: Kind =
    kind("Vertex data", Category::Model, "Vertices of models, kept apart from the models that use them");
static TANGENTS: Kind =
    kind("Tangent-space data", Category::Model, "Surface directions of models, kept apart from the models");
static KIT: Kind = kind("Model kit", Category::Model, "Which parts a person, vehicle or weapon is put together from");
static CLOTH: Kind = kind("Cloth", Category::Model, "Cloth simulation data of a person's clothes");
static PARTICLES: Kind =
    kind("Particles", Category::Particles, "Particle effects such as smoke or sparks, with their rules");
static COLLISION: Kind = kind("Collision", Category::Collision, "Collision shapes that physics uses");
static COLLISIONS: Kind =
    kind("Collision dictionary", Category::Collision, "Several sets of collision shapes stored together");
static FRAGMENT_TUNING: Kind = kind(
    "Fragment settings",
    Category::Settings,
    "How a breakable object behaves: the force it takes, its mass and its parts",
);
static FACES: Kind =
    kind("Facial shapes", Category::Animation, "How the heads of a cutscene move for every expression");
static NAV_MESH: Kind =
    kind("Navigation mesh", Category::Path, "Navigation mesh that characters and vehicles use to find their way");
static NAV_SPATIAL: Kind =
    kind("Navigation points", Category::Path, "Points and links that belong to a navigation mesh");
static PATH_NODES: Kind = kind("Path nodes", Category::Path, "Path nodes of the road and pedestrian network");
static COVER: Kind = kind("Cover points", Category::Path, "Cover points for characters in a map area");
static VEHICLE_RECORDING: Kind =
    kind("Vehicle recording", Category::Path, "A recorded drive that a mission plays back");
static WAYPOINTS: Kind =
    kind("Waypoint recording", Category::Path, "A recorded route that characters follow in missions");
static MAP: Kind = kind("Map placement", Category::Map, "Where objects are placed in the world");
static TYPES: Kind = kind("Object types", Category::Map, "Definitions of the objects that maps can place");
static ZONES: Kind = kind("Map zones", Category::Map, "Names and boxes of the zones of the map");
static OCCLUSION: Kind =
    kind("Occlusion data", Category::Map, "Which places of an area or interior hide others from view");
static HEIGHTS: Kind =
    kind("Height data", Category::Terrain, "The lowest and highest ground of each cell of a map tile");
static INTERFACE_HEIGHTS: Kind =
    kind("Height map", Category::Terrain, "The heights of the whole world, for the map of the interface");
static MASK: Kind = kind("Mask tile", Category::Terrain, "A grid of values for a piece of the map");
static METADATA: Kind = kind("Metadata", Category::Data, "Structured game data in binary form; can be shown as XML");
static MANIFEST: Kind = kind("Manifest", Category::Data, "Which files of an archive need which others");
static META_TEXT: Kind = kind("Game settings (XML)", Category::Xml, "Game data as XML text");
static XML_TEXT: Kind = kind("XML", Category::Xml, "Text data in XML format");
static JSON: Kind = kind("JSON", Category::Data, "Text data in JSON format");
static MISSION: Kind = kind("Mission data (JSON)", Category::Data, "The layout of a job or mission, as JSON text");
static CUTSCENE: Kind = kind("Cutscene", Category::Animation, "What happens in a cutscene, and when");
static CLIPS: Kind = kind("Clip dictionary", Category::Animation, "A set of animation clips");
static ANIMATIONS: Kind =
    kind("Animation dictionary", Category::Animation, "The animations that clips or characters play");
static MOTIONS: Kind =
    kind("Motion dictionary", Category::Animation, "The motions of a set of movements, such as walking");
static MATCHERS: Kind =
    kind("Motion matchers", Category::Animation, "Tables the game picks the next piece of motion with");
static POSES: Kind =
    kind("Pose matcher", Category::Animation, "Poses the game compares a body with, to blend out of a fall");
static SCENE: Kind =
    kind("Animation scene", Category::Animation, "A scene that plays animations of several people together");
static SCENE_DATA: Kind = kind("Animation scene data", Category::Animation, "The data of an animation scene");
static EXPRESSIONS: Kind =
    kind("Expressions", Category::Animation, "Rules that move bones along with others, such as muscles and clothes");
static FILTERS: Kind = kind("Animation filters", Category::Animation, "Which bones an animation moves, and how much");
static MOVE_NETWORK: Kind =
    kind("Animation network", Category::Animation, "How animations are blended into each other (a MoVE network)");
static RIGS: Kind = kind("Rigs", Category::Animation, "The bones that animations and models share");
static JOINT_LIMITS: Kind = kind("Joint limits", Category::Animation, "How far each joint of a body can turn");
static SECONDARY: Kind =
    kind("Secondary motion", Category::Animation, "How loose parts of a person or thing swing along with its motion");
static SECONDARY_MAP: Kind =
    kind("Secondary motion list", Category::Animation, "Which secondary motion belongs to which model");
static FACE_ID: Kind = kind("Facial identity", Category::Animation, "The shape of a person's face, for its animations");
static COMPUTE_SCHEME: Kind =
    kind("Compute scheme", Category::Animation, "How the values of a body are laid out for the graphics card");
static COMPUTE_GRAPH: Kind =
    kind("Compute graph", Category::Animation, "Steps the graphics card takes to animate a body");
static EUPHORIA: Kind = kind("Euphoria character", Category::Animation, "A body of NaturalMotion's physical animation");
static AUDIO: Kind = kind("Audio container", Category::Audio, "Sounds stored together; opens like a folder");
static WAVE: Kind = kind("WAV sound", Category::Audio, "A sound as an ordinary file");
static AUDIO_DATA: Kind = kind(
    "Audio data",
    Category::Audio,
    "Settings of sounds: which ones play when, their volume, mixers, curves and speech",
);
static VIDEO: Kind = kind("Bink video", Category::Video, "A video in the Bink format");
static MOVIE: Kind = kind("Scaleform movie", Category::Video, "A piece of the interface as a Scaleform movie");
static REPLAY: Kind = kind("Replay clip", Category::Video, "A recorded clip of the game's video editor");
static REPLAY_TAG: Kind =
    kind("Replay clip preview", Category::Video, "The preview picture and facts of a recorded clip");
static SCRIPT: Kind = kind("Script", Category::Script, "A compiled game script");
static SCRIPT_SOURCE: Kind = kind("Script source", Category::Script, "The source text of a test script");
static VEHICLE_SCRIPT: Kind =
    kind("Vehicle setup script", Category::Script, "A line of script that sets up the models of an archive");
static TEXT_TABLE: Kind =
    kind("Text table", Category::Language, "A table of in-game texts, such as subtitles and labels");
static NAME_TABLE: Kind = kind("Name table", Category::Table, "The names that belong to an audio data file");
static WEB_PAGE: Kind = kind("Web page", Category::Text, "A page of the game's internet");
static SHADER: Kind = kind("Shader", Category::Data, "Compiled programs for the graphics card");
static SHADER_PRESET: Kind =
    kind("Shader preset", Category::Settings, "Which shader a material uses, and its settings");
static SHADER_PRESETS: Kind = kind("Shader presets", Category::Settings, "The settings of all materials in one file");
static VERTEX_LAYOUT: Kind = kind("Vertex layout", Category::Settings, "Which values each vertex of a model has");
static DECISIONS: Kind =
    kind("Decision settings", Category::Settings, "How characters react to what happens around them");
static STREAMING: Kind = kind("Streaming list", Category::Data, "What a cutscene has to load beforehand, and when");
static DATA: Kind = kind("Data", Category::Data, "A data file; what it holds depends on its name");
static UNKNOWN: Kind = kind("Unnamed data", Category::Data, "Data whose name and purpose are not known");
static SPREADSHEET: Kind = kind("Spreadsheet", Category::Table, "A table of an office program, left in the game");
static TABLE_TEXT: Kind = kind("Table (CSV)", Category::Table, "A table as text, with commas between its values");
static TEXT_LIST: Kind = kind("List", Category::Text, "A list of names, one in a line");
static PATCH: Kind = kind("Data patch", Category::Xml, "Changes to another data file, as XML text");
static TEXT_FILE: Kind = kind("Text", Category::Text, "A plain text file");
static LOG: Kind = kind("Log", Category::Text, "What a program has written down while it ran");
static SETTINGS: Kind = kind("Settings", Category::Settings, "Settings as text");
static CONTROLS: Kind = kind("Controls", Category::Settings, "Which key or button does what");
static PROGRAM: Kind = kind("Program", Category::Script, "A Windows program");
static LIBRARY: Kind = kind("Program library", Category::Script, "Code that programs load");
static MOD_LIBRARY: Kind = kind("ASI mod", Category::Script, "A mod with code that a loader puts into the game");
static LICENCE: Kind = kind("Launcher licence", Category::Other, "What the launcher checks the game's title with");
static INSTALLER: Kind = kind("Steam install script", Category::Settings, "What Steam sets up when it installs");
static CACHE: Kind = kind("Cache", Category::Data, "Data the game or a program makes again when it is missing");
static DISK_IMAGE: Kind = kind("Console disk image", Category::Other, "An image of a console's system software");
static RESOURCE_INDEX: Kind = kind("App resource index", Category::Data, "Names and pictures of a Windows app");
static MANUAL: Kind = kind("PDF document", Category::Text, "A document such as the manual");
static OPEN_AUDIO: Kind = kind(
    "openFormats audio",
    Category::Audio,
    "The description of an exported audio container, for its folder of WAV files",
);
static MOD_PACKAGE: Kind = kind("Mod package", Category::Package, "A package that installs a mod");
static PLUGIN: Kind = kind("OpenRAGE plugin", Category::Package, "A plugin package for OpenRAGE");
static ZIP: Kind = kind("Compressed folder", Category::Package, "Files packed by an ordinary program");

const NOT_KNOWN: &str = "How these files are laid out is not known yet, so only their bytes are shown.";
const NOT_READ_YET: &str = "OpenRAGE does not read this file type yet, so only its bytes are shown.";
const LISTED: &str = "What it holds is listed; it is not understood well enough to be written.";
const ORDINARY: &str = "Not a format of the game; other programs open and save it.";
const CODE: &str = "Program code is neither shown nor changed.";
const SHADERS: &str = "Compiled graphics programs: they can only be replaced as a whole file.";
const TOO_FEW: &str = "The game has only one or two files of this type, too few to work out how they are laid out.";
const RDR2_CLIPS: &str = "Frames and timing can be changed as XML; tags and tracks stay those of the file. Refused are single values and another number of frames where a curve can only be read at every 64th frame, rotations whose squares do not add up to 1, and changes too small to be stored.";
const GTA6_CLIPS: &str = "Frames and timing can be changed as XML; tags and tracks stay those of the file. Refused are rotations whose squares do not add up to 1, changes too small to be stored, and animations that get too large for their blocks: values within the range a track already has, or fewer frames, avoid that.";
const NO_ASSEMBLER: &str = "The instructions can be read, but there is no way to compile a changed script.";
const NO_SCRIPT_WRITER: &str = "The instructions can be read, but not compiled again; scripts are encrypted, and a decrypted one is refused as a replacement.";
const NO_VIDEO_WRITER: &str = "Bink has no open encoder, so a video can only be replaced by another Bink file.";
const MODEL_LIMIT: &str = "An import gives new meshes; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it.";
const GTA4_MODEL: &str = "An import gives new meshes, and openFormats also new values of the shaders; shaders, skeleton and collision stay. glTF leaves out what is not drawn, such as mirrors; OBJ has it.";
const COLLISION_LIMIT: &str =
    "An import replaces the whole shape by triangles, without its spheres, boxes and capsules.";
const XML_LIMIT_GTA6: &str =
    "Values, texts and most lists can be changed; the few files of other layouts are read only.";

const PICTURES: &[Format] = &[Png, Dds];
const MESHES: &[Format] = &[Gltf, Obj];
const OPEN_MESHES: &[Format] = &[Gltf, Obj, OpenFormats];

/// A row of something that is only shown as bytes; the rest is said by the functions below.
const fn row(games: Games, extensions: &'static [&'static str], kind: &'static Kind) -> Row {
    Row { games, extensions, kind, preview: Preview::Bytes, exports: &[], edit: Edit::No, imports: &[], limit: "" }
}

impl Row {
    const fn shown(self, preview: Preview) -> Self {
        Self { preview, ..self }
    }

    const fn export(self, exports: &'static [Format]) -> Self {
        Self { exports, ..self }
    }

    const fn import(self, imports: &'static [Format]) -> Self {
        Self { imports, ..self }
    }

    const fn edit(self, edit: Edit) -> Self {
        Self { edit, ..self }
    }

    const fn limit(self, limit: &'static str) -> Self {
        Self { limit, ..self }
    }

    /// Text in the game's own file, edited as it is.
    const fn text(self) -> Self {
        self.shown(Preview::Text).edit(Edit::Text)
    }

    /// Binary, with a text form that turns back into the file.
    const fn as_text(self) -> Self {
        self.text().export(&[Text]).import(&[Text])
    }

    /// Binary, with an XML form that turns back into the file.
    const fn as_xml(self) -> Self {
        self.shown(Preview::Xml).edit(Edit::Xml).export(&[Xml]).import(&[Xml])
    }

    const fn textures(self) -> Self {
        self.shown(Preview::Textures).edit(Edit::Parts).export(PICTURES).import(PICTURES)
    }

    const fn model(self, exports: &'static [Format]) -> Self {
        self.shown(Preview::Model).export(exports)
    }
}

/// Listed, and the list written as text; there is no way back.
const fn listed(extensions: &'static [&'static str], kind: &'static Kind) -> Row {
    row(GTA6, extensions, kind).shown(Preview::Contents).export(&[Text]).limit(LISTED)
}

/// Every file type of every game. Within a game an extension is in one row only.
pub static TABLE: &[Row] = &[
    // Archives.
    row(ALL, &["rpf"], &ARCHIVE).shown(Preview::Archive).edit(Edit::Parts),
    row(GTA4, &["img"], &ARCHIVE).shown(Preview::Archive).edit(Edit::Parts),
    // Textures and pictures.
    row(GTA4, &["wtd"], &TEXTURES)
        .textures()
        .export(&[Png, Dds, OpenFormats])
        .import(&[Png, Dds, OpenFormats]),
    row(GTA5, &["ytd"], &TEXTURES)
        .textures()
        .export(&[Png, Dds, OpenFormats])
        .import(&[Png, Dds, OpenFormats]),
    row(RDR2, &["ytd"], &TEXTURES).textures(),
    row(GTA6, &["#td"], &TEXTURES)
        .textures()
        .limit("A texture can be replaced by one of the same size, format and mip levels; none can be added, removed or renamed."),
    row(GTA6, &["ttpf"], &TEXTURE_POOL)
        .shown(Preview::Archive)
        .edit(Edit::Parts)
        .limit("Its textures are exported and replaced one by one in the opened pool; the tables of the pool are not fully known, so it is not written anew."),
    row(ALL, &["dds"], &TEXTURE_FILE).shown(Preview::Picture).export(PICTURES).limit(
        "A single texture is replaced as a whole file.",
    ),
    row(ALL, &["png", "jpg", "jpeg", "bmp", "gif", "tga", "webp", "ico"], &PICTURE)
        .shown(Preview::Picture)
        .limit(ORDINARY),
    // Models.
    row(GTA4, &["wdr"], &MODEL).model(OPEN_MESHES).import(OPEN_MESHES).edit(Edit::Parts).limit(GTA4_MODEL),
    row(GTA4, &["wdd"], &MODELS).model(OPEN_MESHES).import(OPEN_MESHES).edit(Edit::Parts).limit(GTA4_MODEL),
    row(GTA4, &["wft"], &FRAGMENT).model(OPEN_MESHES).import(OPEN_MESHES).edit(Edit::Parts).limit(GTA4_MODEL),
    row(GTA5, &["ydr"], &MODEL)
        .model(OPEN_MESHES)
        .import(OPEN_MESHES)
        .edit(Edit::Parts)
        .limit(MODEL_LIMIT),
    row(GTA5, &["ydd"], &MODELS)
        .model(OPEN_MESHES)
        .import(OPEN_MESHES)
        .edit(Edit::Parts)
        .limit(MODEL_LIMIT),
    row(GTA5, &["yft"], &FRAGMENT)
        .model(OPEN_MESHES)
        .import(OPEN_MESHES)
        .edit(Edit::Parts)
        .limit(MODEL_LIMIT),
    row(RDR2, &["ydr"], &MODEL)
        .model(&[Gltf, Obj, Xml])
        .import(&[Gltf, Obj, Xml])
        .edit(Edit::Parts)
        .limit("An OBJ or glTF gives new meshes, the XML a whole new model; textures inside can be replaced and renamed, not added."),
    row(RDR2, &["ydd"], &MODELS)
        .model(&[Gltf, Obj, Xml])
        .import(&[Gltf, Obj, Xml])
        .edit(Edit::Parts)
        .limit("An OBJ or glTF gives one model new meshes, the XML writes all of them; textures inside can be replaced and renamed, not added."),
    row(RDR2, &["yft"], &FRAGMENT)
        .model(&[Gltf, Obj, Xml])
        .import(&[Gltf, Obj, Xml])
        .edit(Edit::Parts)
        .limit("Only the main model is written; physics, cloth and parts with meshes of their own stay."),
    row(GTA6, &["#dr"], &MODEL).model(MESHES).import(&[Obj]).edit(Edit::Parts).limit(GTA6_MODEL),
    row(GTA6, &["#dd"], &MODELS).model(MESHES).import(&[Obj]).edit(Edit::Parts).limit(GTA6_MODEL),
    row(GTA6, &["#ft"], &FRAGMENT).model(MESHES).import(&[Obj]).edit(Edit::Parts).limit(GTA6_MODEL),
    row(GTA6, &["#bdr", "#bft", "#bdd"], &RAY_TRACING)
        .shown(Preview::Model)
        .limit("Shown is the model it belongs to, which can be exported; the tree itself is not read."),
    listed(&["#vert"], &VERTICES),
    listed(&["#tsl"], &TANGENTS),
    row(GTA6, &["#kit"], &KIT).as_xml().limit(XML_LIMIT_GTA6),
    row(NEWER, &["yld"], &CLOTH).as_xml().limit("The numbers of vertices, weights and edges can be changed; none can be added or removed, and the bounds are not shown."),
    // Particles.
    row(GTA4, &["wpfl"], &PARTICLES).as_text(),
    row(GTA5, &["ypt"], &PARTICLES)
        .model(&[Png, Dds, Gltf, Text])
        .edit(Edit::Parts)
        .import(&[Png, Dds, Text])
        .limit("Its textures and the values of its curves can be changed; curves keep their number of points, effects cannot be copied, and the models are only shown."),
    row(RDR2, &["ypt"], &PARTICLES)
        .shown(Preview::Contents)
        .edit(Edit::Parts)
        .export(&[Text])
        .import(&[Text])
        .limit("Effects can be copied and the values of their curves changed; its textures are of a layout that is not read. The path of these files is not known, so the mod loader cannot find them: changes only go into the game's own files."),
    row(GTA6, &["#pt"], &PARTICLES)
        .shown(Preview::Contents)
        .edit(Edit::Text)
        .export(&[Text])
        .import(&[Text])
        .limit("The values of its curves can be changed; curves keep their number of points and effects cannot be copied. Its textures and models are in other files and not shown."),
    // Collisions.
    row(GTA4, &["wbn"], &COLLISION).model(MESHES).import(MESHES).limit(COLLISION_LIMIT),
    row(GTA4, &["wbd"], &COLLISIONS).model(MESHES).import(MESHES).limit(COLLISION_LIMIT),
    row(GTA5, &["ybn"], &COLLISION)
        .model(&[Gltf, Obj, Xml])
        .import(&[Gltf, Obj, Xml])
        .limit("An OBJ or glTF replaces the whole shape by triangles; the XML keeps boxes, spheres, capsules and cylinders."),
    row(RDR2, &["ybn"], &COLLISION)
        .model(&[Gltf, Obj, Xml])
        .import(&[Gltf, Obj, Xml])
        .limit("An OBJ or glTF replaces the whole shape by triangles; the XML also writes layers and simple shapes."),
    row(GTA6, &["#bn"], &COLLISION)
        .model(&[Gltf, Obj, Xml])
        .import(&[Xml])
        .limit("Triangle meshes can be changed as XML, faces added and removed; the number of bounds and simple shapes that stand alone stay as they are."),
    row(GTA4, &["tune"], &FRAGMENT_TUNING).text(),
    row(GTA5, &["ybd"], &COLLISIONS)
        .model(&[Xml, Gltf, Obj])
        .edit(Edit::Xml)
        .import(&[Xml])
        .limit("The materials of simple shapes can be changed as XML; sizes and meshes cannot, as other values of the file depend on them. One file left over from an older version of the game is not read."),
    // Ways.
    row(GTA4, &["wnv"], &NAV_MESH)
        .as_text()
        .limit("Vertices, flags and links can be changed; polygons cannot be added or removed, as other meshes number them."),
    row(GTA5, &["ynv"], &NAV_MESH)
        .model(&[Xml, Gltf])
        .edit(Edit::Xml)
        .import(&[Xml])
        .limit("Values can be changed as XML; polygons cannot be added or removed, as other meshes number them."),
    row(RDR2, &["ynv"], &NAV_MESH)
        .model(&[Xml, Gltf])
        .edit(Edit::Xml)
        .import(&[Xml])
        .limit("Values can be changed; polygons cannot be added or removed, as it is not known well enough how the game sorts them."),
    row(GTA6, &["#nv"], &NAV_MESH).model(&[Gltf]).limit("The mesh is shown; it is not written."),
    listed(&["#sp"], &NAV_SPATIAL),
    row(GTA4, &["nod"], &PATH_NODES).as_text(),
    row(GTA5, &["ynd"], &PATH_NODES).model(&[Xml, Gltf]).edit(Edit::Xml).import(&[Xml]),
    row(GTA6, &["#cov"], &COVER).as_xml().limit(XML_LIMIT_GTA6),
    row(GTA4, &["rrr"], &VEHICLE_RECORDING).as_text(),
    row(NEWER, &["yvr"], &VEHICLE_RECORDING).model(&[Xml, Gltf]).edit(Edit::Xml).import(&[Xml]),
    row(NEWER, &["ywr"], &WAYPOINTS).model(&[Xml, Gltf]).edit(Edit::Xml).import(&[Xml]),
    // Maps.
    row(GTA4, &["wpl"], &MAP).as_text(),
    row(NEWER, &["ymap"], &MAP).as_xml(),
    row(GTA6, &["#map"], &MAP).as_xml().limit(XML_LIMIT_GTA6),
    row(GTA4.and(GTA5), &["ipl"], &MAP).text(),
    row(GTA4.and(GTA5), &["ide"], &TYPES).text(),
    row(NEWER, &["ytyp"], &TYPES).as_xml(),
    row(GTA6, &["#typ"], &TYPES).as_xml().limit(XML_LIMIT_GTA6),
    row(GTA4, &["zon"], &ZONES).text(),
    row(GTA5, &["ypl"], &UNKNOWN).limit(NOT_KNOWN),
    row(RDR2, &["ych"], &OCCLUSION).as_xml(),
    row(GTA6, &["#hdat"], &HEIGHTS)
        .shown(Preview::Picture)
        .export(&[Text])
        .edit(Edit::Text)
        .import(&[Text])
        .limit("The heights and the two corners can be changed as text; holes in a row and other sizes are not possible."),
    row(GTA6, &["#msk"], &MASK)
        .shown(Preview::Picture)
        .export(&[Text])
        .edit(Edit::Text)
        .import(&[Text])
        .limit("The values can be changed as text, but not the size; what they mean is not known."),
    row(GTA6, &["mhiu"], &INTERFACE_HEIGHTS).shown(Preview::Picture).export(&[Text]).limit("Shown as a picture and listed; it is not written, as a word in its header looks like a checksum and is not understood."),
    // Metadata.
    row(NEWER, &["ymt", "pso"], &METADATA).as_xml(),
    row(NEWER, &["ymf"], &MANIFEST).as_xml(),
    row(GTA6, &["#mt", "#fc", "#lfc", "psin"], &METADATA).as_xml().limit(XML_LIMIT_GTA6),
    row(ALL, &["meta"], &META_TEXT).text(),
    row(ALL, &["xml"], &XML_TEXT).text(),
    row(ALL, &["json"], &JSON).text(),
    row(GTA5, &["ugc"], &MISSION).text(),
    row(GTA5, &["patch"], &PATCH).text(),
    // Animation.
    row(GTA4, &["cut"], &CUTSCENE).text(),
    row(GTA5, &["cut"], &CUTSCENE).as_xml(),
    row(GTA5, &["ycd"], &CLIPS)
        .shown(Preview::Animations)
        .edit(Edit::Xml)
        .export(&[Xml])
        .import(&[Xml])
        .limit("Frames and timing can be changed as XML; clips and tracks cannot be added or removed."),
    row(RDR2, &["ycd"], &CLIPS)
        .shown(Preview::Animations)
        .edit(Edit::Xml)
        .export(&[Xml])
        .import(&[Xml])
        .limit(RDR2_CLIPS),
    row(GTA6, &["#cd"], &CLIPS)
        .shown(Preview::Animations)
        .edit(Edit::Xml)
        .export(&[Xml])
        .import(&[Xml])
        .limit(GTA6_CLIPS),
    row(GTA4, &["wad"], &ANIMATIONS)
        .shown(Preview::Animations)
        .edit(Edit::Text)
        .export(&[Text])
        .import(&[Text])
        .limit("A new animation needs the tracks of one that is there."),
    row(GTA4, &["anim"], &ANIMATIONS).limit("Length, tracks and still values are known, but the moving values are streams of bits whose coding is not known."),
    row(RDR2, &["yad"], &ANIMATIONS)
        .shown(Preview::Animations)
        .edit(Edit::Xml)
        .export(&[Xml])
        .import(&[Xml])
        .limit(RDR2_CLIPS),
    row(GTA6, &["#ad"], &ANIMATIONS)
        .shown(Preview::Animations)
        .edit(Edit::Xml)
        .export(&[Xml])
        .import(&[Xml])
        .limit(GTA6_CLIPS),
    row(RDR2, &["ypm"], &MOTIONS).limit("A graph of calculation nodes whose fields are not understood, so only the bytes are shown."),
    listed(&["#pm"], &MOTIONS),
    listed(&["#mmd"], &MATCHERS),
    row(GTA5, &["ypdb"], &POSES).as_xml(),
    row(RDR2, &["ypmd"], &POSES).as_xml().limit("Samples can be changed, added and removed; the points of a pose stay, as the file has a hash of them that nobody knows how to calculate."),
    row(GTA6, &["#pmd"], &POSES).limit(TOO_FEW),
    row(RDR2, &["yas"], &SCENE)
        .as_xml()
        .limit("The path of most of these files is not known, so the mod loader cannot find them: their changes only go into the game's own files."),
    row(GTA6, &["#as"], &SCENE).as_xml().limit(XML_LIMIT_GTA6),
    row(GTA6, &["#ascd"], &SCENE_DATA).as_xml().limit(XML_LIMIT_GTA6),
    row(GTA5, &["yed"], &EXPRESSIONS).as_xml().limit("Constants, springs and weights can be changed; steps and tracks stay, as it is not known how the signature of an expression is made."),
    row(RDR2, &["yed"], &EXPRESSIONS).as_xml().limit("Constants, springs and weights can be changed; steps and tracks stay, as it is not known how the signature of an expression is made. A few files have steps of an unknown size and are refused."),
    row(NEWER, &["yfd"], &FILTERS).as_xml(),
    row(GTA6, &["#fd"], &FILTERS)
        .shown(Preview::Contents)
        .export(&[Text])
        .edit(Edit::Text)
        .import(&[Text])
        .limit("Tracks and weights can be changed as text, and tracks added and removed; filters cannot be added."),
    row(GTA5, &["mrf"], &MOVE_NETWORK).as_xml().limit("Weights, rates, conditions, curves and names of clips can be changed; nodes and transitions stay."),
    row(RDR2, &["mrf"], &MOVE_NETWORK).as_xml().limit("Weights, rates, durations, conditions and names of clips can be changed; nodes and links stay, and the few files that are not fully understood are refused."),
    listed(&["mrf"], &MOVE_NETWORK),
    listed(&["#rd"], &RIGS),
    row(GTA6, &["#jd"], &JOINT_LIMITS)
        .shown(Preview::Text)
        .export(&[Text])
        .edit(Edit::Text)
        .import(&[Text])
        .limit("The angles can be changed as text; sets and joints cannot be added."),
    listed(&["#sm"], &SECONDARY),
    listed(&["#smam"], &SECONDARY_MAP),
    listed(&["#fid"], &FACE_ID),
    listed(&["#cps"], &COMPUTE_SCHEME),
    listed(&["#cg", "#cgc"], &COMPUTE_GRAPH),
    row(GTA4, &["art"], &EUPHORIA).limit("NaturalMotion's own library format, which is not read; only the bytes are shown."),
    // Sound.
    row(GTA4, &[""], &AUDIO)
        .shown(Preview::Sounds)
        .export(&[Wav])
        .import(&[Wav])
        .edit(Edit::Parts)
        .limit("Sounds can be replaced, not added or deleted."),
    row(GTA5, &["awc"], &AUDIO)
        .shown(Preview::Sounds)
        .export(&[Wav, OpenFormats])
        .import(&[Wav, OpenFormats])
        .edit(Edit::Parts)
        .limit("Streamed audio (music, radio) has only the WAV export, and only channels stored as ADPCM can be replaced."),
    row(RDR2, &["awc"], &AUDIO)
        .shown(Preview::Sounds)
        .export(&[Wav])
        .import(&[Wav])
        .edit(Edit::Parts)
        .limit("Sounds can be replaced, not added; streamed audio (music, long speech) is only played. The path of these files is not known, so the mod loader cannot find them: changes only go into the game's own files."),
    row(GTA6, &["awc"], &AUDIO)
        .shown(Preview::Sounds)
        .export(&[Wav])
        .import(&[Wav])
        .edit(Edit::Parts)
        .limit("Sounds can be replaced, not added or deleted; streamed audio and containers with a table that is not understood (one in twelve) are only played."),
    row(GTA5, &["wav"], &WAVE).limit(ORDINARY),
    row(GTA5, &["oac"], &OPEN_AUDIO).text(),
    row(GTA5, &["rel", "dat4", "dat10", "dat15", "dat54", "dat149", "dat150", "dat151"], &AUDIO_DATA)
        .as_xml()
        .limit("Entries can be changed and added, but not removed; many values have no name yet, and speech lines without a type are only bytes in the XML."),
    row(GTA4, &["dat11", "dat12", "dat15", "dat16"], &AUDIO_DATA)
        .as_text()
        .limit("Entries, names and values can be changed as text; most values are only numbers there, as their meaning is not known."),
    row(GTA5, &["nametable"], &NAME_TABLE).as_text(),
    // Video.
    row(GTA4.and(NEWER), &["bik"], &VIDEO).shown(Preview::Video).limit(NO_VIDEO_WRITER),
    row(RDR2.and(GTA6), &["bk2"], &VIDEO).shown(Preview::Video).limit(NO_VIDEO_WRITER),
    row(NEWER.and(GTA6), &["gfx"], &MOVIE)
        .shown(Preview::Contents)
        .export(&[Swf])
        .import(&[Swf])
        .limit("Changed as an SWF file in a Flash program; there is no editor for it here."),
    row(GTA4, &["cli"], &REPLAY).limit("A recording of the game's own memory, frame by frame, which only the game can play."),
    row(GTA4, &["tag"], &REPLAY_TAG).shown(Preview::Picture).export(&[Png]).import(&[Png]).limit("Replace… takes any picture and writes it as the JPEG picture the game expects."),
    // Scripts and texts.
    row(GTA4, &["sco"], &SCRIPT).shown(Preview::Script).limit(NO_ASSEMBLER),
    row(GTA5, &["ysc"], &SCRIPT).shown(Preview::Script).limit(NO_SCRIPT_WRITER),
    row(GTA6, &["#script"], &SCRIPT)
        .shown(Preview::Contents)
        .export(&[Text])
        .limit("Its sizes and texts are listed; the instructions are not understood."),
    row(GTA4, &["sc"], &SCRIPT_SOURCE).text(),
    row(GTA4, &["rbs"], &VEHICLE_SCRIPT).as_text(),
    row(GTA4, &["gxt"], &TEXT_TABLE).as_text(),
    row(GTA5, &["gxt2"], &TEXT_TABLE).as_text(),
    row(RDR2, &["yldb"], &TEXT_TABLE).as_text(),
    row(GTA6, &["#ldb", "#ldbmt"], &TEXT_TABLE)
        .as_xml()
        .limit("Texts can be changed as XML; labels cannot be added."),
    row(GTA4, &["whm"], &WEB_PAGE).as_text().limit("Written as HTML; texts, links, colours, sizes and names of pictures can be changed, tags cannot be added or removed."),
    // Shaders.
    row(GTA4.and(GTA5), &["fxc"], &SHADER).limit(SHADERS),
    row(RDR2, &["fxdb"], &SHADER).limit(SHADERS),
    row(GTA4.and(NEWER), &["sps"], &SHADER_PRESET).text(),
    row(GTA6, &["sps1"], &SHADER_PRESETS).limit(NOT_READ_YET),
    row(GTA4, &["dcl"], &VERTEX_LAYOUT).text(),
    // Other data.
    row(GTA4, &["cmb", "ped"], &DECISIONS).text(),
    row(GTA4.and(GTA5), &["srl"], &STREAMING).as_text(),
    row(GTA4, &["wbs"], &FACES).as_text(),
    row(GTA4, &["dat"], &DATA).text().limit("Files that are text can be edited. Those of speech (speech.dat) have no header or table that says where an entry starts, so only their bytes are shown."),
    row(NEWER.and(GTA6), &["dat"], &DATA).text().limit("Files that are text can be edited; of the others only the bytes are shown."),
    row(RDR2, &[""], &UNKNOWN)
        .limit("Files of a known type are recognised by their contents and listed with its extension; the contents of these are of no known type, so only their bytes are shown."),
    row(GTA5.and(GTA6), &[""], &UNKNOWN).limit(NOT_KNOWN),
    row(GTA6, &["bin"], &UNKNOWN).limit(NOT_KNOWN),
    row(GTA6, &["#datb", "#asd"], &UNKNOWN).limit(TOO_FEW),
    row(ALL, &["csv"], &TABLE_TEXT).text(),
    row(GTA4, &["xls"], &SPREADSHEET).limit("An Excel workbook: extract it, change it with a spreadsheet program and put it back with Replace…."),
    row(GTA4.and(GTA5), &["list"], &TEXT_LIST).text(),
    // What every program brings along.
    row(ALL, &["txt"], &TEXT_FILE).text(),
    row(ALL, &["log"], &LOG).text(),
    row(ALL, &["ini"], &SETTINGS).text(),
    row(GTA4, &["cfg"], &CONTROLS).as_text().limit("Lines can be changed, but not added, removed or moved."),
    row(GTA5.and(RDR2).and(GTA6), &["cfg"], &SETTINGS).text(),
    row(GTA6, &["config"], &SETTINGS).text(),
    row(GTA4.and(GTA5).and(RDR2), &["vdf"], &INSTALLER).text(),
    row(ALL, &["lua", "cs"], &SCRIPT_SOURCE).text(),
    row(ALL, &["exe"], &PROGRAM).shown(Preview::Picture).limit("Its icon, if it has one, is shown; program code is never changed."),
    row(ALL, &["dll"], &LIBRARY).limit(CODE),
    row(ALL, &["asi"], &MOD_LIBRARY).limit(CODE),
    row(GTA4, &["pdf"], &MANUAL).limit(ORDINARY),
    row(GTA4.and(GTA5).and(RDR2), &["rgl"], &LICENCE).limit("An encrypted file of Rockstar's launcher, which only that program reads."),
    row(GTA5, &["cache", "sys"], &CACHE).limit(NOT_KNOWN),
    row(RDR2, &["clip"], &XML_TEXT).text(),
    row(RDR2, &["rphs"], &UNKNOWN).limit(NOT_KNOWN),
    row(GTA6, &["xvd"], &DISK_IMAGE).limit("Belongs to the console's system, not to the game's data."),
    row(GTA6, &["pri"], &RESOURCE_INDEX).limit(ORDINARY),
    row(GTA4.and(GTA5), &["oiv"], &MOD_PACKAGE).limit("Installed, and made from changes, in the window or with `openrage oiv`."),
    row(RDR2.and(GTA6), &["oiv"], &MOD_PACKAGE).limit("The format has no packages for this game."),
    row(ALL, &["orp"], &PLUGIN).limit("Installed from the window or with `openrage plugin`."),
    row(ALL, &["zip", "7z", "rar"], &ZIP).limit(ORDINARY),
];

const GTA6_MODEL: &str = "An import moves the vertices of the most detailed level; their number and the triangles have to stay. Materials change within the size the model has.";
