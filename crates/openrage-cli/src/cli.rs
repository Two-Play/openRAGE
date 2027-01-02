//! Command-line arguments (clap).

use crate::*;

/// The games `--use-game` can name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum GameChoice {
    Gta4,
    Gta5,
    Rdr2,
    Gta6,
}

/// The games `new-ytd` makes dictionaries for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum DictionaryChoice {
    /// GTA IV (.wtd).
    Gta4,
    /// GTA V Legacy.
    Gta5,
    /// GTA V Enhanced.
    Gta5e,
    /// Red Dead Redemption 2.
    Rdr2,
}

impl GameChoice {
    /// The `rage_core::game::Game::key` of the game.
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Gta4 => "gta4",
            Self::Gta5 => "gta5",
            Self::Rdr2 => "rdr2",
            Self::Gta6 => "gta6",
        }
    }
}

#[derive(Parser)]
#[command(name = "openrage", version, about = "Open-source explorer for RAGE engine game files")]
pub(crate) struct Cli {
    /// Game installation directory (remembered after `openrage keys`).
    #[arg(long, global = true, env = "OPENRAGE_GAME_DIR")]
    pub(crate) game: Option<PathBuf>,
    /// Which game to use when the game folder holds the programs of several (`GTAIV.exe` and
    /// `GTA5.exe`, say): for the commands that differ by game (`verify`, `map`, `text --import`,
    /// `xml --set`, `audio`, `keys`). It must be one the folder holds.
    #[arg(long = "use-game", global = true, value_enum, value_name = "GAME")]
    pub(crate) as_game: Option<GameChoice>,

    /// Print results as JSON instead of text (ls, search, history).
    #[arg(long, global = true)]
    pub(crate) json: bool,

    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Subcommand)]
pub(crate) enum Command {
    /// Derive the archive keys from your own game installation and cache them locally.
    Keys {
        /// Game executable to scan (default: GTA5_Enhanced.exe or GTA5.exe in the game directory).
        #[arg(long)]
        exe: Option<PathBuf>,
        /// CodeWalker key blob (magic.dat); required when the executable does not
        /// contain the NG keys in plain form: GTA V Enhanced, and some GTA V
        /// Legacy updates.
        #[arg(long)]
        magic: Option<PathBuf>,
        /// Download CodeWalker's key blob (magic.dat) from its GitHub repository
        /// into OpenRAGE's settings folder and use it. OpenRAGE ships no keys:
        /// this fetches them from CodeWalker, only when you ask for it.
        #[arg(long, conflicts_with = "magic")]
        download_magic: bool,
    },
    /// List a directory, an archive, or a directory inside an archive.
    Ls {
        /// Virtual path relative to the game directory, e.g. `x64a.rpf/data`.
        #[arg(default_value = "")]
        path: String,
        /// Recurse into subdirectories and nested archives.
        #[arg(short, long)]
        recursive: bool,
    },
    /// Show details about an archive or an entry.
    Info { path: String },
    /// Extract files, directories or whole archives, optionally converting them on the way out.
    Extract {
        /// One or more virtual paths; they all go into the output directory.
        #[arg(required = true)]
        paths: Vec<String>,
        /// Output directory.
        #[arg(short, long, default_value = ".")]
        out: PathBuf,
        /// Unpack nested archives into directories instead of writing them as .rpf files
        /// (one path, without --as).
        #[arg(long)]
        expand_archives: bool,
        /// Convert while extracting: `png` or `dds` (texture dictionaries become a folder of
        /// images), `xml` (metadata), `glb` (models as glTF with their textures), `obj` (models and collisions that
        /// can be read back), `wav` (audio containers as WAV files), `text` (text tables and GTA IV's files with a
        /// text form), `swf` (Scaleform movies), `openformats` (models and texture dictionaries of GTA IV and GTA V, and
        /// GTA V's audio, as OpenIV's text files), `all` (png, xml, glb, wav, text and swf). Other files are written as they are;
        /// `openrage formats` lists what each type can become.
        #[arg(long = "as", value_name = "FORMAT", default_value = "raw")]
        format: String,
    },
    /// Read and decode every entry to check that all archives can be processed.
    Verify {
        /// Limit the check to this virtual path.
        #[arg(default_value = "")]
        path: String,
        /// Instead of archives, check every texture dictionary: parse it and decode all textures.
        #[arg(long)]
        textures: bool,
        /// Instead of archives, parse every model (.ydr, .yft, .ydd).
        #[arg(long, conflicts_with = "textures")]
        models: bool,
        /// Instead of archives, decode every sound of every audio container (.awc).
        #[arg(long, conflicts_with_all = ["textures", "models"])]
        audio: bool,
        /// Instead of archives, parse every clip dictionary (.ycd; GTA VI .#cd) and evaluate its frames.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio"])]
        animations: bool,
        /// Instead of archives, convert every metadata file (.ymap, .ytyp, .ymt, .ymf, .cut, .pso, .rel, .dat54, …) to XML.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations"])]
        meta: bool,
        /// Instead of archives, convert every text table (.gxt2, .nametable) and streaming list (.srl) to text and back,
        /// checking that the result is identical (or says the same, for a .gxt2 whose labels
        /// are in another order).
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations", "meta"])]
        text: bool,
        /// Instead of archives, parse every particle dictionary (.ypt): effects, textures and models.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations", "meta", "text"])]
        particles: bool,
        /// Instead of archives, read every collision file (.ybn, .ybd) and build its meshes.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations", "meta", "text", "particles"])]
        collisions: bool,
        /// Instead of archives, read every path file (.ynd nodes, .ynv navigation meshes, .yvr and .ywr
        /// recordings) and other file with an XML form of its own (.yfd frame filters, .ypdb pose matchers, .ybd collision
        /// dictionaries), and
        /// write each anew from its XML.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations", "meta", "text", "particles", "collisions"])]
        paths: bool,
        /// Instead of archives, disassemble every script (.ysc) and check every jump.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations", "meta", "text", "particles", "collisions", "paths"])]
        scripts: bool,
        /// Instead of archives, read the header of every Scaleform movie (.gfx) and Bink video (.bik, .bk2),
        /// and decode the first second of every video.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations", "meta", "text", "particles", "collisions", "paths", "scripts"])]
        media: bool,
        /// Instead of archives, read every GTA IV cutscene (.cut): its sections, the clips of
        /// its actors and camera in the animation dictionaries next to it, and its models.
        #[arg(long, conflicts_with_all = ["textures", "models", "audio", "animations", "meta", "text", "particles", "collisions", "paths", "scripts", "media"])]
        cutscenes: bool,
        /// With --textures: also rebuild every dictionary and check that it reads back identically.
        /// With --models: write every GTA V drawable (.ydr, .yft, .ydd) anew with its own
        /// meshes and check that it reads back identically; GTA IV: every .wdr, .wdd and .wft.
        /// With --collisions: write every GTA V collision (.ybn, and those of .ydr) anew
        /// from its own triangles and check that it reads back the same; GTA IV: .wbn, .wbd and .wft.
        /// With --animations: write every GTA V .ycd anew from its XML, as it is and with every
        /// animation stored anew, and check that it reads back the same; GTA IV: every .wad.
        /// With --audio: GTA IV: write every sound file anew and compare the bytes.
        /// With --meta: convert every metadata file (.ymap, .ytyp, .ymt, .ymf, .pso, .rel, …) to XML
        /// and back, and check that it comes out the same or at least holds the same data.
        /// GTA VI: check that every resource survives extraction unchanged; with --meta also that
        /// every value of the metadata files would be written the way it is stored.
        /// GTA IV without --textures: rebuild the table of every .rpf package in memory and
        /// check that it matches the stored one byte for byte (nothing is written).
        /// RDR2 without --textures: edit a temporary copy of every archive (top-level ones up to
        /// 512 MB, and every nested one) with the RPF8 writer, check that every entry reads back
        /// as it should, undo the edit and check that the copy is the original again.
        #[arg(long)]
        rebuild: bool,
        /// GTA VI, with --rebuild or --meta: only check this many files, spread evenly over the
        /// archives below the path.
        #[arg(long, value_name = "FILES")]
        sample: Option<usize>,
        /// With --models: write every model (.ydr, .yft, .ydd; GTA IV .wdr, .wft, .wdd) and texture dictionary as
        /// OpenIV openFormats text and read it back, checking that nothing changes; models are
        /// also imported back onto themselves (meshes written anew) and must hold the same
        /// detail levels, models and vertices as the original.
        #[arg(long, requires = "models")]
        openformats: bool,
    },
    /// Convert a metadata file (.ymap, .ytyp, .ymt, .ymf, .cut, .pso), a clip dictionary (.ycd), a GTA V
    /// or Red Dead Redemption 2 collision (.ybn), a GTA V collision dictionary (.ybd), a GTA VI collision or clip
    /// dictionary (.#bn, .#cd, .#ad), or a Red Dead Redemption 2 model (.ydr, .ydd, .yft) to XML.
    ///
    /// What reads the XML back: `replace-model` for collisions (.ybn) and models; for the others `import-xml` (GTA V
    /// and GTA VI) and `--set` (Red Dead Redemption 2), or `ycd-write` for a .ycd as a file of its own.
    Xml {
        /// Virtual path of the file; for a .ycd, a .ybn or a Red Dead Redemption 2 model, also a file on disk.
        path: String,
        /// Write the XML to this file instead of printing it.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Print the readable structure (as in the GUI) instead of the XML.
        #[arg(long, conflicts_with = "out")]
        tree: bool,
        /// RDR2: write this XML file, an edited copy of what `--out` gives, back into the metadata
        /// file or clip dictionary (.ymap, .ytyp, .ymt, .ymf, .ycd; in lml/replace).
        #[arg(long, value_name = "XML", conflicts_with_all = ["out", "tree"])]
        set: Option<PathBuf>,
    },
    /// Write a GTA V metadata or audio data file (.ymap, .ytyp, .ymt, .ymf, .pso, .rel, …) or clip dictionary (.ycd)
    /// anew from its edited XML (`openrage xml PATH -o FILE` gives the XML). Only structures the
    /// original file describes can be used; fields left out of the XML become zero. Of a clip
    /// dictionary, the frames of animations and the timing of clips can change.
    /// GTA VI (#mt, #map, #typ, #ldbmt, psin, rbf0, …): takes the values of the edited XML, and in
    /// files whose layout allows it longer texts, added and removed entries of lists. Of its collisions (#bn) the
    /// polygons, materials and flags of triangle meshes can change, of its clip dictionaries (#cd, #ad) the
    /// frames of animations and the timing of clips.
    ImportXml {
        /// Virtual path of the file the XML belongs to.
        path: String,
        /// The edited XML.
        file: PathBuf,
        /// Write the new game file to this file.
        #[arg(short, long, required_unless_present = "mods")]
        out: Option<PathBuf>,
        /// Put the new file into the mods folder in place of the original (can be undone).
        #[arg(long, conflicts_with = "out")]
        mods: bool,
    },
    /// RDR2: write XML (as `xml` prints it, edited) as a file of its own, for a resource's
    /// `stream` folder: a .ymap or .ytyp, or a `_manifest.ymf`. The structures come from template
    /// files, the game's own or yours (a .ytyp with rooms and portals, say): the first is the base and
    /// the others add the structures it lacks. A PSO file takes PSO templates, such as stock
    /// `_manifest.ymf` files (names in it are written as hashes).
    XmlWrite {
        /// The XML file.
        xml: PathBuf,
        /// Where to write the file.
        #[arg(short, long)]
        out: PathBuf,
        /// A file on disk or a virtual path of the game; at least one (repeat for more).
        #[arg(short, long, required = true)]
        template: Vec<String>,
        /// Store the pages as they are, as an archive editor wants them (default: deflated,
        /// as in a resource's `stream` folder).
        #[arg(long)]
        stored: bool,
    },
    /// RDR2: write a clip dictionary (.ycd) with new animations, for a resource's `stream`
    /// folder. The XML (`RDR2ClipDictionary`, as `openrage xml` and animation exporters write it) gives the
    /// dictionary's name, the clip's name and timing and the frames of the animations; everything
    /// else comes from the template, whose animations must have the same names and track lists.
    YcdWrite {
        /// The XML file.
        xml: PathBuf,
        /// The original clip dictionary: a file on disk or a virtual path of the game.
        #[arg(short, long)]
        template: String,
        /// Where to write the file; the game finds the dictionary by this file name.
        #[arg(short, long)]
        out: PathBuf,
        /// Store the pages as they are, as an archive editor wants them (default: deflated,
        /// as in a resource's `stream` folder).
        #[arg(long)]
        stored: bool,
    },
    /// Compare two files: their bytes, for GTA VI resources also their parts, flags and name, and
    /// for metadata the lines of their XML. Each is a virtual path or a file on disk.
    Compare {
        a: String,
        b: String,
        /// Show at most this many differences of each kind.
        #[arg(long, default_value_t = 20)]
        max: usize,
    },
    /// Put a map file (.ymap) together: its objects with their models and textures
    /// (builds the world cache on first use).
    Map {
        /// Virtual path of the .ymap (GTA IV: .wpl; GTA VI: .#map, or none for the whole map from afar; none with
        /// --check).
        path: Option<String>,
        /// Render a picture of the whole map file (PNG).
        #[arg(long)]
        render: Option<PathBuf>,
        /// Camera angle around the map for --render, in degrees.
        #[arg(long, default_value_t = -130.0, allow_hyphen_values = true)]
        yaw: f32,
        /// Write the map file's objects as one glTF scene (.glb), centred on the origin.
        #[arg(short = 'o', long, visible_alias = "out")]
        export: Option<PathBuf>,
        /// Check every map file of the game: how many of its objects have a model.
        #[arg(long, conflicts_with_all = ["path", "render", "export"])]
        check: bool,
    },
    /// List the map objects near a point of the world (builds the world cache on first use).
    World {
        x: f32,
        y: f32,
        z: f32,
        /// Radius in metres.
        #[arg(long, default_value_t = 30.0)]
        radius: f32,
    },
    /// Import native names for script disassembly from a NativeDB-style natives.json.
    Natives { file: PathBuf },
    /// Look for a new OpenRAGE version on GitHub and install it.
    ///
    /// Release downloads (the AppImage, or the folder of a .tar.gz or .zip)
    /// are updated in place after the download was checked against the
    /// release's SHA-256 sums; the Flatpak and own builds are only told.
    Update {
        /// Only tell whether there is a new version, install nothing.
        #[arg(long)]
        check: bool,
        /// Offer pre-releases too (default: the `update_prereleases` setting).
        #[arg(long)]
        pre: bool,
    },
    /// List every file type of the games: what it is, how it is shown, exported, edited and imported, and what is
    /// not possible and why.
    Formats {
        /// Only this game: gta4, gta5, gta5e (Enhanced), rdr2 or gta6.
        // (Not `game`: that is the folder every command takes.)
        #[arg(value_name = "GAME")]
        only: Option<String>,
        /// Print the page docs/formats.md.
        #[arg(long)]
        markdown: bool,
    },
    /// Show OpenRAGE's licence, its credits and the licences of all third-party crates it contains.
    Licenses {
        /// Show the full licence text of this crate (or of `openrage` for the GPL, `notice` for NOTICE.md).
        #[arg(long, value_name = "CRATE")]
        text: Option<String>,
        /// Print every licence text (as in THIRD_PARTY_LICENSES.md).
        #[arg(long, conflicts_with = "text")]
        all: bool,
    },
    /// Set up the Red Dead Redemption 2 archive keys from your own game and store them locally.
    ///
    /// The cipher tables come from RDR2.exe; the keys from a memory dump of your running
    /// game or a key file, recognised by decrypting your archives. OpenRAGE ships no keys.
    Rdr2Keys {
        /// The RDR2 game folder (with RDR2.exe and the archives).
        game: PathBuf,
        /// A memory dump of the running game (e.g. from Task Manager: "Create dump file").
        #[arg(long)]
        dump: Option<PathBuf>,
        /// A key file of length-prefixed blocks, such as Swage's secrets.bin.
        #[arg(long)]
        file: Option<PathBuf>,
    },
    /// Find names for Red Dead Redemption 2's archive entries in the game's own files.
    ///
    /// Entries only carry a hash of their name; this searches every file for
    /// strings that match (once, a few minutes) and caches the hits. A list of
    /// names (one per line) can be added with --import.
    Rdr2Names {
        /// The RDR2 game folder.
        game: PathBuf,
        /// Add names from a text file (one path or name per line) instead of searching.
        #[arg(long)]
        import: Option<PathBuf>,
    },
    /// GTA VI: use a list of paths (one per line) to name archive entries, and count how many
    /// entries have a name. OpenRAGE ships no such list; a path only names an entry whose
    /// stored hashes it has. The environment variable OPENRAGE_GTA6_NAMES takes the place of the
    /// remembered list (empty: none).
    Gta6Names {
        /// Remember this list and use it from now on.
        #[arg(long, conflicts_with_all = ["no_list", "download"])]
        list: Option<PathBuf>,
        /// Download the list a contributor offers (checked by its SHA-256), remember and use it.
        #[arg(long, conflicts_with = "no_list")]
        download: bool,
        /// Forget the remembered list.
        #[arg(long)]
        no_list: bool,
        /// Count the named entries of the game's archives, without and with the list.
        #[arg(long)]
        count: bool,
        /// With --count: only archives whose path starts with this, e.g. `data.rpf`.
        #[arg(long, requires = "count")]
        only: Option<String>,
    },
    /// Show a Red Dead Redemption 2 ped (people and animals): its outfits and the files of their parts.
    Rdr2Ped {
        /// The ped, e.g. `cs_johnmarston` (none: list all peds).
        name: Option<String>,
        /// Show only this outfit (counted from 0).
        #[arg(long)]
        outfit: Option<usize>,
        /// Check every outfit of every ped: all parts must be found in the game.
        #[arg(long, conflicts_with_all = ["name", "outfit"])]
        check: bool,
        /// With --check: also put every ped together (its first outfit) as the viewer does.
        #[arg(long, requires = "check")]
        load: bool,
    },
    /// Inspect Red Dead Redemption 2 archives (RPF8): a file or every .rpf in a folder.
    Rpf8 {
        path: PathBuf,
        /// List the entries of archives whose table is not encrypted.
        #[arg(long)]
        list: bool,
        /// Instead of only reading files, parse every texture dictionary and decode every texture.
        #[arg(long, group = "rebuildable")]
        textures: bool,
        /// Instead of only reading files, parse every model (.ydr, .yft, .ydd).
        #[arg(long, group = "rebuildable")]
        models: bool,
        /// Instead of only reading files, read every text table (.yldb) and count its strings.
        #[arg(long, group = "rebuildable", conflicts_with_all = ["textures", "models"])]
        text: bool,
        /// Instead of only reading files, convert all metadata (.ymap, .ytyp, .ymt, .ymf) to XML.
        #[arg(long, group = "rebuildable", conflicts_with_all = ["textures", "models", "text"])]
        meta: bool,
        /// With --meta: convert every PSO file to XML and back, and check that it comes out the
        /// same bytes or at least reads back to the same XML; write every metadata resource
        /// (.ymap, .ytyp, some .ymt) from its XML, unchanged and edited. With --textures: write every texture
        /// dictionary in place, anew, and with textures added, removed and resized. With --text:
        /// write every text table from its text, unchanged and edited. Checks that each reads
        /// back as written (in memory only).
        /// With --collisions: check the hierarchy of every collision file and write it anew from its
        /// own triangles (those without primitives), then check that it reads back the same.
        /// With --anims: write every animation anew from its own frames and check that it reads
        /// back the same.
        /// With --audio (Red Dead Redemption 2): write the plain sounds of every container anew, which must give the
        /// same file, and new audio for its first sound, which must change nothing else.
        /// With --models: export every drawable and dictionary (.ydr, .ydd) as XML, build it again
        /// from that XML and check that it gives the same XML.
        #[arg(long, requires = "rebuildable")]
        rebuild: bool,
        /// Instead of only reading files, decode every sound of every audio container.
        #[arg(long, group = "rebuildable", conflicts_with_all = ["textures", "models", "text", "meta"])]
        audio: bool,
        /// Instead of only reading files, parse every clip dictionary (.ycd; GTA VI .#cd) and evaluate its frames.
        #[arg(long, group = "rebuildable", conflicts_with_all = ["textures", "models", "text", "meta", "audio"])]
        anims: bool,
        /// Instead of only reading files, read every collision file (.ybn); with --list, one line of counts per file.
        #[arg(long, group = "rebuildable", conflicts_with_all = ["textures", "models", "text", "meta", "audio", "anims"])]
        collisions: bool,
        /// Instead of only reading files, write every vehicle and waypoint record (.yvr, .ywr), navigation mesh
        /// (.ynv), frame filter (.yfd) and pose matcher (.ypmd) anew from its XML, unchanged and with records
        /// changed, added and removed, and check that each reads back as written (in memory only). Of those shown in 3D, the
        /// shape is read too.
        #[arg(long, conflicts_with_all = ["textures", "models", "text", "meta", "audio", "anims", "collisions"])]
        forms: bool,
    },
    /// Show facts about a Scaleform movie (.gfx) or a Bink video (.bik, .bk2).
    Media {
        path: String,
        /// For a Bink video: write its pictures as PNG files into this directory.
        #[arg(long)]
        frames: Option<PathBuf>,
        /// Only write every n-th picture.
        #[arg(long, default_value_t = 1, requires = "frames")]
        every: usize,
        /// For a Bink video: write its sound as a WAV file (the second track and on as `name.2.wav` …).
        #[arg(long)]
        wav: Option<PathBuf>,
        /// For a .gfx: write it as a Flash file (.swf) for Flash tools such as JPEXS or Ruffle.
        #[arg(long)]
        swf: Option<PathBuf>,
        /// GTA V: write an edited Flash file (from --swf) back as the .gfx (mods folder; undo with
        /// `openrage undo`). Refused if the tool that saved it dropped Scaleform's own tags.
        #[arg(long, value_name = "SWF")]
        import_swf: Option<PathBuf>,
    },
    /// Disassemble a script (.ysc): functions, jumps, strings and native calls.
    Script {
        /// Virtual path of the .ysc.
        path: String,
        /// Write the disassembly to this file instead of printing it.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Only list the script's strings.
        #[arg(long)]
        strings: bool,
    },
    /// Show what a particle dictionary (.ypt; GTA IV .wpfl effect list) contains: effects, emitters, textures, models.
    Particles {
        /// Virtual path of the .ypt or .wpfl.
        path: String,
    },
    /// Show a text table (.gxt2 and RDR2 .yldb as OpenIV .oxt text, .nametable one name per line; GTA IV .gxt), or a GTA IV placement file (.wpl), animations (.wad), effect list (.wpfl), path nodes (.nod), navigation mesh (.wnv), vehicle recording (.rrr), web page (.whm, as HTML), vehicle script (.rbs), facial shapes (.wbs), streaming list (.srl, also GTA V) or audio configuration (.dat11 to .dat16), GTA V path nodes (.ynd) or a navigation mesh (.ynv) or vehicle or waypoint records of GTA V and RDR2 (.yvr, .ywr) as XML, particles of RDR2 (.ypt), or a GTA VI height map or mask tile (.#hdat, .#msk), animation filters (.#fd), joint limits (.#jd) or the list of what another kind holds.
    Text {
        /// Virtual path of the file.
        path: String,
        /// Write the text to this file instead of printing it; with --import: write the changed
        /// file there and leave the game alone.
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Read this edited text and write the file back (mods folder; RDR2: lml/replace; GTA IV: update folder,
        /// or the game files when chosen; undo with `openrage undo`).
        #[arg(long, value_name = "TEXT")]
        import: Option<PathBuf>,
    },
    /// Replace the meshes of a GTA V (or Red Dead Redemption 2) drawable (.ydr), fragment (.yft: vehicles, their
    /// mod parts) or drawable dictionary (.ydd: peds, clothing) with a Wavefront OBJ or glTF (.glb,
    /// .gltf) model. The model's shaders and textures stay; the file's materials go to the shaders they are named after
    /// (`name#2`: shader 2, as `model --export` writes them), else in order. Vehicles: OBJ
    /// parts named like a bone (`door_dside_f`, `bonnet`) move with it, parts named after the
    /// wheel (`wheel_lf`) replace its model, other parts move with the body. Dictionaries: parts
    /// named after a drawable (`uppr_000_u`) replace it. Models blended between bones take the
    /// weights of a glTF whose joints are named like the bones, else those of the original's nearest
    /// vertex. A collision file (.ybn) gets the OBJ as its collision, or the bounds of a `.ybn.xml` (as `xml`
    /// writes it) with their boxes, spheres, capsules, cylinders, materials, flags and colours.
    ///
    /// GTA IV: the same for drawables (.wdr), fragments (.wft) and drawable dictionaries (.wdd).
    /// What an OBJ has no place for (vertex colours, bone weights) comes from the original's
    /// nearest vertex. New textures go into a .wdr itself; those of a .wft or .wdd into the
    /// texture dictionary (.wtd) the model uses. A collision file (.wbn, or a .wbd: objects named
    /// after its collisions, others with --drawable) gets the OBJ as its collision. --collision (.wft): parts of the collision named
    /// like those of the original (`chassis`, `door_dside_f`) replace them. Not tried in the
    /// running game yet.
    ///
    /// Red Dead Redemption 2: drawables (.ydr), drawable dictionaries (.ydd: ped parts, clothing;
    /// --drawable picks one of several) and the main drawable of fragments (.yft), written with
    /// --out or put into lml/replace with --mods (with `write-target game`: into the game's archive
    /// itself, as with `put`). A .ydd with one drawable named like its file takes the name of the
    /// output file. The OBJ's meshes replace the original's, OBJ materials go to its shaders in
    /// order (--shader: all on one), and --lod adds up to three further detail levels. The drawable
    /// keeps its own textures; those of the OBJ are not used. The new vertices of a skinned drawable
    /// take the bones and weights of a glTF whose joints are named like the bones, else those of the
    /// original's nearest vertex; where several parts of it share a shader (the two leaves of a
    /// door), all take those of the first part.
    /// A .yft whose main drawable is its cloth (flags, awnings, tents) is refused.
    ///
    /// Red Dead Redemption 2 collision (.ybn): the OBJ becomes one bound. A
    /// collision XML (`<RDR2Bounds type="Composite">`, one bound per layer) instead of the OBJ
    /// gives each layer its own type and include flags (names like `CF_MAP_TYPE_MOVER`, or
    /// numbers), and materials by name (capitals matter: `ROCK` and `rock` are different
    /// materials) or number, with room, procedural id, ped density and flags. The file
    /// that is replaced must have a composite as its collision. --donor lends the structures if
    /// it has no triangle mesh bound.
    ///
    /// GTA VI (.#dr, .#ft, .#dd): moves the vertices and texture coordinates to those of an OBJ that
    /// `openrage model PATH -o x.obj` wrote; their number and the triangles must be the same.
    /// GTA VI collision (.#bn): replaces the triangles of the bounds the file's objects are named
    /// after (`bound_0`, as the export names them); the others stay.
    ///
    /// Instead of an OBJ, a `.ydr.xml` file (the `RDR2Drawable` XML of Blender's Sollumz add-on)
    /// builds a new drawable of its own: its shaders with their textures, samplers and values, up
    /// to four detail levels, the vertex layouts. A `.ydd.xml` file builds a `.ydd` the same way,
    /// also with skinned models (ped parts, clothing) and a skeleton of their own. Textures listed
    /// in a TextureDictionary are embedded, read as DDS from the folder named like the XML
    /// (`model.ydr.xml`: `model/`). The `Bounds` of a drawable is embedded as its collision
    /// (composite, triangle mesh, box, sphere, capsule, cylinder). The path only names the file;
    /// nothing of the original is used. A `.yft.xml` file (`RDR2Fragment`) is different: the path
    /// is the fragment (in the game or a loose file) its drawable goes into, which keeps its
    /// skeleton, physics, collision and textures.
    ReplaceModel {
        /// The model in the game, e.g. `x64i.rpf/levels/gta5/props/…/prop_x.ydr` or
        /// `x64e.rpf/levels/gta5/vehicles.rpf/adder.yft`.
        path: String,
        /// The model file: .obj, .glb or .gltf (RDR2 and GTA V collisions also .xml).
        obj: PathBuf,
        /// Write the new drawable to this file.
        #[arg(short, long, required_unless_present = "mods")]
        out: Option<PathBuf>,
        /// Put the new drawable into the mods folder in place of the original (can be undone).
        #[arg(long, conflicts_with = "out")]
        mods: bool,
        /// Put every OBJ material on this shader of the drawable (but those named `#n` on shader n).
        #[arg(long)]
        shader: Option<u16>,
        /// Further detail levels, from closest to furthest (up to three model files).
        #[arg(long, num_args = 1)]
        lod: Vec<PathBuf>,
        /// Keep the drawable's textures instead of embedding the ones the OBJ's materials name.
        #[arg(long)]
        no_textures: bool,
        /// Drawable dictionaries (.ydd): the drawable (name or index) for the OBJ's parts that
        /// are named after none.
        #[arg(long)]
        drawable: Option<String>,
        /// Drawables (.ydr): build the collision from this OBJ model instead of keeping the
        /// original (OBJ materials named like a collision material, e.g. CONCRETE, get it). GTA IV
        /// fragments (.wft): replace the parts of the collision the OBJ's objects are named after.
        #[arg(long, value_name = "OBJ")]
        collision: Option<PathBuf>,
        /// Red Dead Redemption 2 collision files (.ybn) without a triangle mesh bound: a collision
        /// file (a path in the game, or a loose file) to copy the structure from.
        #[arg(long, value_name = "PATH")]
        donor: Option<String>,
    },
    /// Export a model or texture dictionary of GTA V or GTA IV, or a GTA V audio container, as OpenIV
    /// openFormats text files: .ydr and .wdr → .odr, .yft and .wft → .oft, .ydd and .wdd → .odd,
    /// .ytd and .wtd → .otd, .awc → .oac, with meshes (.mesh), skeletons (.skel), textures (.dds) or
    /// sounds (.wav, .yclip) in a folder named after the file.
    ExportOpenformats {
        /// The file in the game, e.g. `x64i.rpf/levels/gta5/props/…/prop_x.ydr`.
        path: String,
        /// Folder to write into.
        #[arg(short, long, default_value = ".")]
        out: PathBuf,
    },
    /// Import openFormats files (.odr, .oft, .odd, .otd, .oac) onto the game file they belong to: its
    /// meshes, detail levels and embedded textures (dictionaries: textures) are replaced, its
    /// shaders, skeleton and physics stay. Of an audio container, sounds are replaced and added. GTA V Legacy and
    /// Enhanced, and GTA IV, where the numbers of the shaders are taken over too.
    ImportOpenformats {
        /// The file in the game, e.g. `x64i.rpf/levels/gta5/props/…/prop_x.ydr`.
        path: String,
        /// The main openFormats file (`prop_x.odr`).
        file: PathBuf,
        /// Write the new game file to this file.
        #[arg(short, long, required_unless_present = "mods")]
        out: Option<PathBuf>,
        /// Put the new file into the mods folder in place of the original (can be undone).
        #[arg(long, conflicts_with = "out")]
        mods: bool,
    },
    /// Show a model (.ydr, .yft, .ydd; GTA IV .wdr, .wft, .wdd; GTA VI .#dr, .#ft, .#dd) and optionally export it
    /// as glTF (.glb) or Wavefront OBJ (.obj), which `replace-model` reads again.
    Model {
        /// Virtual path of the model.
        path: String,
        /// Write the model as .glb (the first drawable of a .ydd) or, all of it with its detail levels and
        /// pictures beside it, as .obj. Collisions too. GTA VI: an .obj has the vertices to move.
        #[arg(short = 'o', long, visible_alias = "out")]
        export: Option<PathBuf>,
        /// Overwrite files that are there already. Without it an export as .obj writes nothing if one of its
        /// files (.obj, .mtl, pictures, detail levels) would replace another.
        #[arg(short, long, requires = "export")]
        force: bool,
        /// Vehicles of GTA IV and V: which extras (`extra_1` …: spoilers, roofs, signs) the .glb and the picture
        /// have: `all`, `none` or their numbers (`1,5`). Without it the .glb has all of them, each as an object
        /// of its own, and the picture those the game could show together.
        #[arg(long, value_name = "WHICH")]
        extras: Option<String>,
        /// Render a preview image (PNG).
        #[arg(long)]
        render: Option<PathBuf>,
        /// Camera angle around the model for --render, in degrees.
        #[arg(long, default_value_t = -130.0, allow_hyphen_values = true)]
        yaw: f32,
        /// Pose the model with a clip for --render: `<path of .ycd>:<clip name>[@seconds]`.
        #[arg(long)]
        anim: Option<String>,
        /// RDR2 ped outfit files (`…/metapeds.rpf/<ped>.ymt`): which outfit to put together (default 0).
        #[arg(long)]
        outfit: Option<usize>,
    },
    /// List the clips of a clip dictionary (.ycd; Red Dead Redemption 2 .yad; GTA IV .wad; GTA VI .#cd and .#ad), or the motions of a GTA VI motion dictionary (.#pm).
    Clips {
        /// Virtual path of the .ycd file.
        path: String,
        /// Print the values of every track of this clip at a few frames.
        #[arg(long)]
        clip: Option<String>,
    },
    /// Show a GTA IV cutscene (.cut): its sections, cast with their models and clips,
    /// and subtitles.
    Cutscene {
        /// Virtual path of the .cut file.
        path: String,
        /// Also load every actor's model with its textures, as the scene window does, and time it.
        #[arg(long)]
        models: bool,
        /// Also load the map objects around the cutscene (within this many metres), as the
        /// scene window does, and time it.
        #[arg(long)]
        map: Option<f32>,
    },
    /// List the sounds of an audio container (.awc; GTA IV: a sound file in pc/audio/sfx) and
    /// optionally export them as WAV, give the sounds of GTA IV, GTA V, GTA VI and
    /// Red Dead Redemption 2 new audio from WAV files,
    /// or describe a GTA V audio data file (.rel, .dat54, .dat151, …): what it holds and its entry types.
    Audio {
        /// Virtual path of the .awc, .rel or .dat54 file, or GTA IV sound file.
        path: String,
        /// Export every sound into this folder as .wav (not for audio data files).
        #[arg(short = 'o', long, visible_alias = "out")]
        export: Option<PathBuf>,
        /// GTA IV, GTA V, GTA VI and Red Dead Redemption 2: give sounds the audio of this WAV file (repeatable).
        /// The sounds of a bank or container are found by the file's name (`doors_0a1b2c3d.wav`, as
        /// exported, or the sound's name). A streamed sound of GTA IV (radio, cutscenes) takes one file;
        /// the channels of a GTA V stream are found by name too. GTA V's sounds need mono files.
        /// Red Dead Redemption 2's streams cannot be changed, and its new sounds are stored as PCM or
        /// ADPCM, as some of the game's own are. GTA VI's streams cannot be changed either; its sounds are
        /// stored as Opus, as the game's own are.
        #[arg(long, value_name = "WAV", group = "replace_any", conflicts_with_all = ["export", "entries", "find", "entry"])]
        replace: Vec<PathBuf>,
        /// GTA V streams (music, radio, cutscenes): give a channel the audio of a WAV file, as
        /// `CHANNEL=FILE.wav` (repeatable; channels count from 0, as `openrage audio` lists them).
        /// A WAV with several channels is mixed down to mono, and another sample rate is converted to
        /// the channel's (8-, 16-, 24- and 32-bit PCM and 32-bit float are read). It must not be
        /// longer than the channel; a shorter one is followed by silence. Each channel is given once;
        /// the other channels stay as they are.
        #[arg(long, value_name = "CHANNEL=WAV", group = "replace_any", conflicts_with_all = ["export", "entries", "find", "entry"])]
        replace_channel: Vec<String>,
        /// With --replace or --replace-channel: write the changed file here and leave the game alone.
        #[arg(long, value_name = "FILE", requires = "replace_any")]
        save: Option<PathBuf>,
        /// For an audio data file (.rel, .dat54, …): list all its entries (name or hash, type, size).
        #[arg(long, conflicts_with = "export")]
        entries: bool,
        /// For an audio data file: list the entries whose name, type or hash matches this text
        /// (the name behind a hash is found by typing it).
        #[arg(long, value_name = "TEXT", conflicts_with = "export")]
        find: Option<String>,
        /// For an audio data file: show what this entry holds (its name, `hash_XXXXXXXX` or `0xXXXXXXXX`):
        /// its decoded fields, or its references and bytes.
        #[arg(long, value_name = "NAME", conflicts_with_all = ["export", "entries", "find"])]
        entry: Option<String>,
    },
    /// GTA VI: count the textures of a texture pool (.ttpf) and optionally export them as PNG.
    Ttpf {
        /// The pool file.
        path: PathBuf,
        /// Export the textures into this folder as .png, named by their number.
        #[arg(short = 'o', long, visible_alias = "out")]
        export: Option<PathBuf>,
        /// The first texture to read.
        #[arg(long, default_value_t = 0)]
        from: usize,
        /// How many textures to read (default: all).
        #[arg(long)]
        count: Option<usize>,
        /// Read the largest mip level that is at most this many pixels wide and high.
        #[arg(long)]
        max_side: Option<u32>,
    },
    /// Red Dead Redemption 2 shader databases (.fxdb, extracted to a file): list their shaders, or
    /// write the compiled code of some of them. Needs no game folder.
    Shaders {
        /// The database file.
        file: PathBuf,
        /// Only the shaders with this text in their name, or with this number (repeatable).
        #[arg(long)]
        name: Vec<String>,
        /// Write the code of each into this folder (without it, the names are listed).
        #[arg(short, long)]
        out: Option<PathBuf>,
    },
    /// List the textures of a texture dictionary (.ytd, .wtd, .#td) or a model, export or change them.
    Textures {
        /// Virtual path of the file, or a file on disk: a full path, or one starting with `./` or `../`. A file
        /// on disk is changed where it is; its first version stays beside it as `NAME.bak`. That needs no game.
        path: String,
        /// Export all textures into this folder (DDS, like OpenIV).
        #[arg(short = 'o', long, visible_alias = "out")]
        export: Option<PathBuf>,
        /// Export PNG images instead of DDS (top mip level only).
        #[arg(long)]
        png: bool,
        /// Replace or add a texture from a picture (PNG, JPEG, TGA, BMP, WebP) or a DDS file: `name=file` (repeatable).
        /// A picture is resized (--size), given mip levels and compressed (--format); a DDS file is used as it is.
        /// The changed dictionary is written into the mods folder, like OpenIV, unless --save is given.
        /// GTA VI: only a texture of the same size, format and mip levels; the path can also be a texture
        /// pool (`x.ttpf`, the name is then the texture's number or key).
        #[arg(long = "set", value_name = "NAME=FILE")]
        sets: Vec<String>,
        /// Many at once: a picture or DDS file, or a folder of them (repeatable). Each replaces the texture named
        /// like the file, or is added under that name. A folder written by --export goes back in this way.
        #[arg(long = "set-all", value_name = "PATH")]
        set_all: Vec<PathBuf>,
        /// Give a texture another name: `old=new` (repeatable). Models refer to textures by name: those that use
        /// it look for the old name until they are changed too.
        #[arg(long = "rename", value_name = "OLD=NEW")]
        renames: Vec<String>,
        /// Remove a texture (repeatable); also written into the mods folder.
        #[arg(long = "remove", value_name = "NAME")]
        removes: Vec<String>,
        /// Write the changed dictionary to this file (a resource file, e.g. for a stream folder) and leave the game
        /// and its mods folder alone.
        #[arg(long, value_name = "FILE")]
        save: Option<PathBuf>,
        /// How pictures are stored: auto (BC1, or BC3 with transparency), bc1, bc3 (dxt5), bc4, bc5, bc7 or rgba.
        /// Default: the format of the texture being replaced, else auto.
        #[arg(long, value_name = "FORMAT")]
        format: Option<String>,
        /// Resize pictures to WIDTHxHEIGHT, or `same` for the size of the texture being replaced.
        /// Default: the picture's own size.
        #[arg(long, value_name = "WxH")]
        size: Option<String>,
        /// Mip levels of pictures. Default: all, down to 4 pixels.
        #[arg(long, value_name = "N")]
        mips: Option<u32>,
        /// Store pictures as colour (sRGB) textures; default: as the texture being replaced.
        #[arg(long, conflicts_with = "linear")]
        srgb: bool,
        /// Store pictures as data (linear) textures, e.g. normal maps.
        #[arg(long)]
        linear: bool,
    },
    /// List the materials of a model (.ydr, .yft, .ydd, .wdr, .wft, .wdd, .#dr, .#ft, .#dd): its shaders with their
    /// textures and numbers. Or change them.
    Materials {
        /// Virtual path of the model, or a file on disk: a full path, or one starting with `./` or `../`. A file
        /// on disk is changed where it is; its first version stays beside it as `NAME.bak`.
        path: String,
        /// The drawable, for models that have several.
        #[arg(long, value_name = "N")]
        drawable: Option<usize>,
        /// Give a parameter another value (repeatable). MATERIAL is its number in the list, or the name of its
        /// shader for all that have it. VALUE is the name of a texture (`none`: no texture; GTA VI: its key), or
        /// numbers with spaces or commas between them; those left out at the end stay.
        #[arg(long = "set", value_name = "MATERIAL:PARAMETER=VALUE", allow_hyphen_values = true)]
        sets: Vec<String>,
        /// Give a material another preset of the same shader (GTA IV, GTA V Legacy; repeatable).
        #[arg(long = "preset", value_name = "MATERIAL=PRESET")]
        presets: Vec<String>,
        /// When a material is drawn (repeatable): 0 to 7, or solid, see-through, decals, cutout.
        #[arg(long = "bucket", value_name = "MATERIAL=BUCKET")]
        buckets: Vec<String>,
        /// Write the changed model to this file and leave the game and its mods folder alone.
        #[arg(long, value_name = "FILE")]
        save: Option<PathBuf>,
    },
    /// Make a new texture dictionary: empty, or from a folder of pictures and DDS files.
    ///
    /// Each file becomes a texture named after it (`rock_ab.png` makes `rock_ab`). Pictures are resized, given mip
    /// levels and compressed as for `textures --set`; a DDS file is used as it is. Names ending in `_nm`, `_n`,
    /// `_ma` or `_mb` are stored as data (linear), all others as colour (sRGB). Needs no game.
    NewYtd {
        /// Folder with the pictures (PNG, JPEG, TGA, BMP, WebP) and DDS files; subfolders are not read. Without
        /// it the dictionary is empty: `textures --set` adds to it.
        folder: Option<PathBuf>,
        /// The game it is for.
        #[arg(long = "for", value_name = "GAME", default_value = "rdr2")]
        game_kind: DictionaryChoice,
        /// The dictionary to write (a resource file, e.g. for a stream folder).
        #[arg(short, long, value_name = "FILE")]
        out: PathBuf,
        /// How pictures are stored: auto (BC1, or BC3 with transparency), bc1, bc3 (dxt5), bc4, bc5, bc7 or rgba.
        #[arg(long, value_name = "FORMAT")]
        format: Option<String>,
        /// Resize every picture to WIDTHxHEIGHT. Default: the picture's own size.
        #[arg(long, value_name = "WxH")]
        size: Option<String>,
        /// Mip levels of pictures. Default: all, down to 4 pixels.
        #[arg(long, value_name = "N")]
        mips: Option<u32>,
        /// Store every picture as colour (sRGB), whatever its name.
        #[arg(long, conflicts_with = "linear")]
        srgb: bool,
        /// Store every picture as data (linear), whatever its name.
        #[arg(long)]
        linear: bool,
    },
    /// Build or update the search index (only changed archives are re-read).
    Index,
    /// Search the index: names, hashes (`0xB779A091`, decimal) and file contents.
    ///
    /// Operators narrow the hits down, and may stand alone:
    ///   ext:ydr,ytd        the name ends in one of these extensions
    ///   in:x64e.rpf        the path has a part starting with this (in:levels/gta5)
    ///   in:/x64e.rpf/data  below this folder or archive, counted from the game folder
    ///   kind:resource      file, resource, archive or folder
    ///   only:name          only name, hash or text hits
    ///   size:>1mb          >, >=, <, <=, a range 10kb..2mb, or an exact size
    /// ext:, in: and kind: can be negated: -ext:xml, -in:mods. Paths with spaces go in quotes: in:"my mods".
    ///
    /// A single word with `*` (any characters) or `?` (one) is the pattern of a name: `*.ytd`, `prop_?_a*`;
    /// with a `/`, of the end of the path: `gta5/*.ymap`.
    #[command(verbatim_doc_comment)]
    Search {
        query: String,
        /// Maximum number of hits.
        #[arg(short = 'n', long, default_value_t = 50)]
        limit: usize,
        /// Only show game text in this language (`german`, `american`, …, or `all`).
        /// Defaults to the language of your system locale.
        #[arg(long)]
        lang: Option<String>,
    },
    /// Show the OpenIV `mods` folder: which files replace game files, and what changed inside them.
    Mods {
        /// List every added, removed and modified entry inside the modded archives.
        #[arg(long)]
        changes: bool,
        /// Compare the contents of every entry (slower; default compares metadata
        /// and the contents of entries up to 256 KiB).
        #[arg(long)]
        deep: bool,
        /// GTA VI: write all changed files to this folder, or to this file if it ends with .zip.
        #[arg(long, value_name = "PATH", conflicts_with_all = ["changes", "deep"])]
        export: Option<PathBuf>,
        /// GTA VI: put the files of such a folder or .zip into the mods folder (one step to undo).
        #[arg(long, value_name = "PATH", conflicts_with_all = ["changes", "deep", "export"])]
        install: Option<PathBuf>,
    },
    /// Put a local file into an archive (written into the mods folder, like OpenIV).
    ///
    /// An exported file (`x.ymt.xml` or `x.swf` for `x.ymt` or `x.gfx`) becomes the game's format again, with the
    /// file that is there as its template; without one it is refused, except a movie.
    ///
    /// GTA VI: kept as a single file in the mods folder. A file that OpenRAGE exported in another
    /// form (`x.#mt.xml`, `x.#dr.obj`, `x.swf`, a picture for a `.#td`) becomes the game's format again.
    Put {
        /// Local file.
        file: PathBuf,
        /// Target virtual path inside an archive; a trailing `/` keeps the file name.
        target: String,
    },
    /// Remove a file or folder from an archive (in the mods folder).
    Rm { path: String },
    /// Rename or move a file or folder inside its archive (in the mods folder).
    Mv { from: String, to: String },
    /// Create a folder inside an archive (in the mods folder).
    Mkdir { path: String },
    /// Create an empty map (.ymap) or object type file (.ytyp), to be edited as XML.
    ///
    /// GTA V: in an archive or a folder. Red Dead Redemption 2: in an archive. It is written like an imported file
    /// (into the mods folder); `openrage xml` gives its XML, `import-xml` or `xml --set` takes it back.
    NewMap {
        /// Virtual path of the new file, e.g. `x64/mine.ymap`.
        path: String,
    },
    /// New archives (RPF7, GTA V): empty, or packed from a folder. In the GTA V game
    /// folder they go into the mods folder (undo with `openrage undo`); elsewhere
    /// they are written where asked.
    #[command(subcommand)]
    Archive(ArchiveCommand),
    /// Red Dead Redemption 2 particle files (.ypt): show them, export their values as text and apply edits
    /// (values, names, copies of effects) to a loose file. Needs no game folder.
    #[command(subcommand)]
    Ypt(YptCommand),
    /// Red Dead Redemption 2 loose resource files (RSC8: .ypt, .ytd, .ydr, ...): get the
    /// decompressed pages to work on them with other tools, and pack them again. Needs no game folder.
    #[command(subcommand)]
    Resource(ResourceCommand),
    /// GTA V DLC packs of your own: `dlc.rpf` with setup2.xml and content.xml,
    /// added to dlclist.xml so the game loads it.
    #[command(subcommand)]
    Dlc(DlcCommand),
    /// OpenIV packages (.oiv) for GTA V, GTA IV and its episodes, in the formats 1.x and 2.x: show, install into
    /// the mods folder (GTA IV: update), uninstall, make.
    #[command(subcommand)]
    Oiv(OivCommand),
    /// GTA V: ASI mods (story mode only), their loader, and on Linux the Proton
    /// setting that lets the loader run. Without a command: what is installed
    /// and why mods would not load.
    Asi {
        #[command(subcommand)]
        cmd: Option<AsiCommand>,
    },
    /// Plugins: list, enable or disable them, preview files and run their actions.
    #[command(subcommand)]
    Plugin(PluginCommand),
    /// Show the changes made to the mods folder, newest first.
    History,
    /// Undo the newest change to the mods folder.
    Undo {
        /// Remove the newest history entry without undoing it, if it cannot be undone
        /// (damaged, or naming a path outside the game). Nothing in the game is changed.
        #[arg(long)]
        discard_damaged: bool,
    },
    /// Where changes go: `update` (the game's mods, update or lml/replace folder, default)
    /// or `game` (the game's own files, originals kept). Without a value: show it.
    WriteTarget { target: Option<String> },
    /// Game files changed in place whose originals are kept.
    Originals {
        /// Put the original of this file back (path relative to the game folder).
        #[arg(long, value_name = "PATH")]
        restore: Option<String>,
        /// Put every kept original back.
        #[arg(long, conflicts_with = "restore")]
        restore_all: bool,
        /// Restore without asking (the changes leave the history).
        #[arg(short, long)]
        yes: bool,
    },
    /// Write archives in the overlay folder (mods, update or lml/replace) anew without the space that
    /// replaced and removed files left behind. The old archive is kept for `openrage undo`, so its disk
    /// space is only free once the history no longer has it.
    Defragment {
        /// Archives (virtual paths), e.g. `update/update.rpf`.
        #[arg(required = true)]
        archives: Vec<String>,
    },
    /// Rewrite an archive with replaced/added/removed entries, OpenIV style (experimental).
    #[command(hide = true)]
    Repack {
        /// Archive to rewrite (virtual path).
        archive: String,
        /// Output file.
        #[arg(short, long)]
        out: PathBuf,
        /// `inner/path=local_file`; may reach into nested archives. RSC7 files become resources.
        #[arg(long = "set")]
        sets: Vec<String>,
        /// Inner path to remove.
        #[arg(long = "remove")]
        removes: Vec<String>,
    },
    /// Show the texture dictionaries an archetype takes its textures from: the one its .ytyp names
    /// and the ones above it, each with its file (builds the world cache on first use).
    ///
    /// Red Dead Redemption 2 manifests list them for terrain, LOD and area models: a prop's chain is the one dictionary.
    Archetype {
        /// Name of the archetype (a model's name, as a .ytyp lists it; `hash_XXXXXXXX` for one named by its hash).
        name: String,
    },
    /// Extract every copy of a file, from the base game and from each update or DLC pack, to one
    /// folder for each copy named after the archive it comes from (needs the search index).
    ///
    /// NAME is the whole file name, as `ytyp` files and `.ytd` dictionaries are asked for (`p_barrel.ytd`):
    /// not a part of it, not a path. What was extracted is listed with the archive of each copy.
    Copies {
        name: String,
        /// Folder to extract into (one subfolder for each copy).
        #[arg(short, long)]
        out: PathBuf,
        /// Convert as `extract --as` does (default: as they are).
        #[arg(long = "as", default_value = "raw")]
        format: String,
    },
    /// Search all archives of the game for entries whose name contains PATTERN.
    ///
    /// With `*` (any characters) or `?` (one), PATTERN is the whole name (`*.ytd`), or with a `/` the end of the
    /// path (`gta5/*.ymap`).
    Find {
        pattern: String,
        /// Limit the search to this virtual path.
        #[arg(long, default_value = "")]
        r#in: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum PluginCommand {
    /// List the installed plugins and where they are looked for.
    List,
    /// Show what a plugin adds and which permissions it asks for.
    Info { id: String },
    /// Enable a plugin, granting the permissions it asks for.
    Enable {
        id: String,
        /// Grant without asking.
        #[arg(short, long)]
        yes: bool,
    },
    /// Disable a plugin.
    Disable { id: String },
    /// Install a plugin package (.orp) into your plugin folder (it stays off
    /// until you enable it; an update keeps your choice).
    Install {
        file: PathBuf,
        /// Install without asking.
        #[arg(short, long)]
        yes: bool,
    },
    /// Remove a plugin installed into your plugin folder.
    Uninstall {
        id: String,
        /// Remove without asking.
        #[arg(short, long)]
        yes: bool,
    },
    /// Pack a plugin folder (plugin.toml, the .wasm, README/LICENSE) into a package (.orp).
    Pack {
        dir: PathBuf,
        /// Where to write the package (default: <id>-<version>.orp).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// The built component, if it is not in the folder (e.g. target/wasm32-wasip2/release/x.wasm).
        #[arg(long)]
        wasm: Option<PathBuf>,
    },
    /// Show a file the way a plugin previews it.
    Preview {
        /// Virtual path in the game (or a file on disk with --file).
        path: String,
        /// The plugin to use (default: the one that previews this file type).
        #[arg(long)]
        plugin: Option<String>,
        /// Read PATH from disk instead of from the game.
        #[arg(long)]
        file: bool,
        /// Save an image preview as PNG.
        #[arg(long)]
        png: Option<PathBuf>,
        /// Save a 3D model preview as glTF (.glb).
        #[arg(long)]
        glb: Option<PathBuf>,
    },
    /// Run one of a plugin's tools (the windows of the Tools menu) and print
    /// its result; without --set, its fields keep their starting values.
    Tool {
        /// The plugin.
        id: String,
        /// The tool (as listed by `openrage plugin info`).
        tool: String,
        /// A field's value, e.g. --set value=0x1F; repeatable.
        #[arg(long = "set", value_name = "FIELD=VALUE")]
        set: Vec<String>,
    },
    /// Run a plugin's action on files (or, for batch actions, folders and
    /// archives), save what it produces and apply its changes to the mods folder.
    Run {
        /// The plugin.
        id: String,
        /// The action (as listed by `openrage plugin info`).
        action: String,
        /// Virtual paths in the game (or files on disk with --file).
        #[arg(required = true)]
        paths: Vec<String>,
        /// Read the PATHS from disk instead of from the game.
        #[arg(long)]
        file: bool,
        /// Files from disk for actions that ask for them (e.g. a patch); repeatable.
        #[arg(long)]
        pick: Vec<PathBuf>,
        /// Folder to save the results in (needed when the action produces files).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Apply changes to the mods folder without asking.
        #[arg(short, long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum AsiCommand {
    /// Put a disabled ASI mod back into the game folder.
    Enable { name: String },
    /// Put an ASI mod aside so the loader skips it (nothing is deleted).
    Disable { name: String },
    /// Copy an .asi file into the game folder (recorded in the history: `openrage undo` removes it).
    Install { file: PathBuf },
    /// Linux: let Proton load the game's ASI loader instead of Wine's own DLL
    /// (`on`), or take that back (`off`). The game must not be running.
    Proton {
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
}

#[derive(Subcommand)]
pub(crate) enum ArchiveCommand {
    /// Create an empty archive.
    New {
        /// The new archive (a local path ending in .rpf; GTA IV: .img).
        file: PathBuf,
        /// Replace an existing file outside the game folder.
        #[arg(short, long)]
        force: bool,
    },
    /// Pack a folder into a new archive: subfolders become folders, subfolders
    /// named `*.rpf` nested archives, files starting with `RSC7` resources.
    /// With an --out ending in .img: an image archive of GTA IV, which holds no folders.
    Pack {
        /// The folder to pack.
        dir: PathBuf,
        /// The new archive (default: the folder's name with .rpf, next to it).
        #[arg(short, long)]
        out: Option<PathBuf>,
        /// Replace an existing file outside the game folder.
        #[arg(short, long)]
        force: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum DlcCommand {
    /// Create a pack. In the game it goes into the mods folder as
    /// update/x64/dlcpacks/<NAME>/dlc.rpf and is added to dlclist.xml; one
    /// `openrage undo` takes both back.
    New {
        /// The pack's name: lowercase letters, digits and _, starting with a letter.
        name: String,
        /// What the pack holds: `empty` (only the manifests), `vehicles`
        /// (vehicles.meta, carcols.meta, … and .yft/.ytd) or `stream` (models,
        /// textures, collisions and maps).
        #[arg(long, default_value = "empty")]
        kind: String,
        /// The folder with the pack's files (needed for `vehicles` and `stream`).
        #[arg(long, value_name = "DIR")]
        from: Option<PathBuf>,
        /// Write the pack into <DIR>/<NAME>/dlc.rpf instead of the game.
        #[arg(long, value_name = "DIR", conflicts_with = "oiv")]
        out: Option<PathBuf>,
        /// Write an OpenIV package that installs the pack (and its line in
        /// dlclist.xml) instead of changing the game.
        #[arg(long, value_name = "FILE")]
        oiv: Option<PathBuf>,
        #[command(flatten)]
        package: PackageArgs,
        /// Do not add the pack to dlclist.xml.
        #[arg(long)]
        no_list: bool,
        /// Load order (later packs win where two change the same file).
        #[arg(long, default_value_t = openrage_app::dlc_pack::DEFAULT_ORDER)]
        order: u32,
        /// Only show where the files would go; nothing is written.
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum OivCommand {
    /// Show a package and what installing it would change (nothing is written).
    Info {
        file: PathBuf,
        /// Which of several contents to look at: its number or name (`2`, `IV: Install`).
        #[arg(long, value_name = "NAME")]
        content: Option<String>,
    },
    /// Install a package into the mods folder (GTA IV: update).
    Install {
        file: PathBuf,
        /// Which of several contents to install: its number or name, as `info` lists them.
        #[arg(long, value_name = "NAME")]
        content: Option<String>,
        /// Install without asking.
        #[arg(short, long)]
        yes: bool,
    },
    /// List installed packages.
    List,
    /// Undo everything a package installed.
    Uninstall {
        name: String,
        /// Uninstall without asking.
        #[arg(short, long)]
        yes: bool,
    },
    /// Make a package of the changes in the mods folder (GTA IV: update; as `openrage mods
    /// --changes` lists them); new entries of dlclist.xml become XML additions.
    Export {
        /// The package to write.
        #[arg(short, long)]
        out: PathBuf,
        /// Only changes whose path starts with this (repeatable), e.g. `update/update.rpf`.
        #[arg(long, value_name = "PATH")]
        only: Vec<String>,
        /// Only list the changes that would go in; nothing is written.
        #[arg(long)]
        list: bool,
        /// The package format; 1.1 (GTA IV only) is for versions of OpenIV from before GTA V.
        #[arg(long, value_enum, default_value_t)]
        package_format: PackageFormatArg,
        #[command(flatten)]
        package: PackageArgs,
    },
    /// Make a package of a folder laid out like the game: `update/update.rpf/
    /// common/data/x.meta` goes into that archive; folders named `*.rpf` (GTA IV: also `*.img`) are archives.
    Pack {
        dir: PathBuf,
        /// The game the package is for (default: GTA IV if DIR has its folders pc, TLAD or TBoGT, else the open game).
        #[arg(long, value_enum)]
        target: Option<PackageTargetArg>,
        /// The package format; 1.1 (GTA IV only) is for versions of OpenIV from before GTA V.
        #[arg(long, value_enum, default_value_t)]
        package_format: PackageFormatArg,
        /// The package to write (default: the folder's name with .oiv, next to it).
        #[arg(short, long)]
        out: Option<PathBuf>,
        #[command(flatten)]
        package: PackageArgs,
    },
}

/// The format of a new package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub(crate) enum PackageFormatArg {
    #[default]
    #[value(name = "2.2")]
    New,
    #[value(name = "1.1")]
    Old,
}

/// The game a new package is for. One that only changes the episodes says so by itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum PackageTargetArg {
    Gta5,
    Gta4,
}

/// What a new package says about itself.
#[derive(Args, Clone)]
pub(crate) struct PackageArgs {
    /// The package's name, shown when installing it.
    #[arg(long = "name", id = "package_name", value_name = "NAME")]
    pub(crate) name: Option<String>,
    /// major.minor, optionally with a tag: 1.0, 1.2 Beta.
    #[arg(long, default_value = "1.0")]
    pub(crate) version: String,
    #[arg(long)]
    pub(crate) author: Option<String>,
    /// A web page of the mod or its author.
    #[arg(long)]
    pub(crate) web: Option<String>,
    /// One line about the package.
    #[arg(long)]
    pub(crate) description: Option<String>,
    /// The long description, read from a text file.
    #[arg(long, value_name = "FILE")]
    pub(crate) description_file: Option<PathBuf>,
    /// A PNG shown with the package.
    #[arg(long, value_name = "PNG")]
    pub(crate) icon: Option<PathBuf>,
}

#[derive(Subcommand)]
pub(crate) enum ResourceCommand {
    /// Write the decompressed pages (virtual, then physical) and, next to them, `<OUT>.json` with the header.
    Unpack {
        file: PathBuf,
        /// The file the pages go into.
        #[arg(long)]
        out: PathBuf,
    },
    /// Make a resource file from pages and their header.
    Pack {
        /// The pages; their length must be the one the page flags ask for.
        raw: PathBuf,
        /// The resource file to write.
        #[arg(long)]
        out: PathBuf,
        /// The header: `version`, `virtualFlags`, `physicalFlags`. Default: `<RAW>.json`.
        #[arg(long)]
        meta: Option<PathBuf>,
        /// Write the pages uncompressed instead of in Oodle "stored" blocks.
        #[arg(long)]
        no_oodle: bool,
    },
}

#[derive(Subcommand)]
pub(crate) enum YptCommand {
    /// Effects, events and the rules they use.
    Show { file: PathBuf },
    /// Every keyframe list as an editable `set` line (see `apply`).
    Export { file: PathBuf },
    /// Apply edits and write a new file next to the original (the original is never touched). Lines are:
    /// `set emitter|particle RULE class:m_propKFP[#N]=VALUES` (`1,0,0,1`, a curve `0:..;1:..`, or `*=` to multiply),
    /// `rename OLD NEW` (no longer than OLD), `asset NEW`, `clone emitter|particle SRC NEW`,
    /// `clone effect SRC NEW [EVENT:EMITTER:PARTICLE ...]`, `remove RULE ptxu_Class`, `shader RULE NAME v,v,v,v`,
    /// `technique RULE NAME`, `texture NAME`.
    Apply {
        file: PathBuf,
        /// The file to write.
        #[arg(long)]
        out: PathBuf,
        /// A text file with one line per edit (`#` starts a comment).
        #[arg(long)]
        script: Option<PathBuf>,
        /// One edit line; can be repeated.
        #[arg(long)]
        op: Vec<String>,
        /// Write the pages uncompressed instead of in Oodle "stored" blocks.
        #[arg(long)]
        no_oodle: bool,
    },
}
