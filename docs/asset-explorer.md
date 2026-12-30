# Seitennavigation und Asset Explorer: Entwurf

Status: Schritte 1–6 gebaut für GTA V, GTA IV mit seinen Episoden, GTA VI und RDR2 (Navigation, ModHub-Seite; Fahrzeuge, Waffen, Peds und Props mit Bildern und Detailansicht). Bei anderen Spielen ist die Gruppe *Assets* ausgeblendet.

## 1. Layout

```
┌──────────┬──────────────────────────────────────────────┬───────────────┐
│ ☰        │ Werkzeugleiste des Bereichs                  │               │
│ Dateien  │ (File Explorer: heutige Leiste unverändert)  │ Detailspalte  │
│ ModHub   ├──────────────────────────────────────────────┤ (nur Asset    │
│ Assets   │ Asset Explorer:                              │  Explorer)    │
│  Fahrz.  │ [Kategorie ▾] [Sortierung ▾]   327 Einträge  │ Vorschaubild  │
│  Waffen  │ (Alle 327)(suv 42)(sedan 34)…  ← Filterchips │ Name, Anzeige-│
│  Peds    │ ┌────┐┌────┐┌────┐┌────┐                     │ name, Klasse  │
│  Props   │ │Bild││Bild││Bild││Bild│  Kachelraster       │ Kennzahlen    │
│ ──────   │ │name││name││name││name│                     │ Hashes        │
│ Verlauf  │ └────┘└────┘└────┘└────┘                     │ Metadaten-    │
│ Favoriten│                                              │ tabelle       │
│ Werkzeuge│                                              │ (handling …)  │
└──────────┴──────────────────────────────────────────────┴───────────────┘
```

- **Leiste links**, einklappbar auf eine Spalte mit Symbolen (Breite und Zustand in
  `settings.conf`). Gruppen mit Überschrift wie im Referenzbild: *Spiel* (Dateien,
  ModHub), *Assets* (Fahrzeuge, Waffen, Peds, Props), *Welt*, *Werkzeuge*.
- **Umschalten wie Tabs**: Jeder Bereich behält seinen Zustand (Pfad, Auswahl,
  Scrollposition). Der File Explorer bleibt die heutige Ansicht, nur rechts von der
  Leiste. Menüleiste und Tastenkürzel bleiben, `Strg+1…n` wechselt den Bereich.
- **ModHub**: zieht vorhandene Funktionen zusammen (OIV installieren, ASI-Mods,
  Mod-Overlay `mods/`, DLC-Liste, Mod-Loader-Hinweis) und zeigt später den Mod Store
  aus `docs/mod-store.md`. Die Menüpunkte unter *Mods* bleiben als Abkürzung.
- **Asset Explorer**: Kachelraster mit Filterchips nach Klasse, Suche nach Name und
  Hash, Detailspalte rechts. „Im File Explorer zeigen“ springt zur Datei im Archiv.

### Weitere Bereiche (Vorschläge)

| Bereich | Inhalt | Grundlage im Code |
|---|---|---|
| Welt / Karte | 3D-Karte, Orte, Interiors (`ytyp`/`ymap`) | Menü *Karte des Spiels (3D)*, `rage-formats::world` |
| Verlauf | zuletzt geöffnete Dateien und Archive | `history.slint` |
| Favoriten | Lesezeichen mit Ordnern | `favourites.slint` |
| Werkzeuge | Plugin-Werkzeuge, Native-Namen, Schlüssel | Menü *Werkzeuge* |
| Texte | GXT2-/Text-Einträge durchsuchen | `rage-formats::text` |
| Audio | Sounds, Radiosender | `sound.slint` |
| Vergleich | zwei Builds/Mods gegeneinander | `rage-mods::compare` |

## 2. Datenquellen pro Spiel

| Kategorie | GTA V (Legacy/Enhanced) | RDR2 | GTA IV | GTA VI |
|---|---|---|---|---|
| Fahrzeuge | `vehicles.meta` (Modell, Anzeigename, Klasse, Hersteller), `handling.meta`, `carcols.meta`/`carvariations.meta` (Liveries, Mods); Modelle `*.yft` in `vehicles.rpf` + DLC-Packs | `vehicles.meta`/`handling.meta` (XML wie in GTA V); Modelle in `vehicles.rpf` | `vehicles.ide`, `handling.dat` (Text) | `vehicle_metadata.rpf` (je Fahrzeug eine `.#mt`), `vehiclehandling.#mt`, Anzeigenamen aus `GLOBAL.#ldbmt`; Modelle `*.#ft` unter `levels/americas/vehicles/` |
| Waffen | `weapons*.meta`, `weaponcomponents.meta`, `weaponarchetypes.meta` | `weapons.ymt`, Modelle und Bauteile über den Gegenstandskatalog `catalog_sp.ymt`/`catalog_mp.ymt` | `weaponinfo.xml` | `weapon_metadata.rpf` (Waffen, Elemente, Zusammenbau); Modelle in `weapons.rpf`, einige unter den Props |
| Peds | `peds.meta`, Komponenten aus `*.ymt` | `metapeds.ymt`, Outfits aus `metapeds*.rpf` | `peds.ide` | `metapeds.#mt`; Namen und Kleidung aus `character_kits_streamed.rpf`, Outfits aus `kitped_definitions.#mt`; Skelette in `metaped_fragments.rpf`, Körperteile in `metapeds_*.rpf` |
| Props | Archetypen aus `*.ytyp` | `*.ytyp` unter `levels/rdr3/props/` | `*.ide` | Archetypen aus den `.#typ` unter `levels/americas/props/` |

DLC-Packs überschreiben Basisdaten: Reihenfolge wie im Spiel (`dlclist.xml`,
`update.rpf` zuletzt). Der Index (`rage-index`) liefert die Fundstellen, damit nicht
bei jedem Start alle Archive gelesen werden.

### Kategorien in GTA V

| Bereich | Einträge | Klasse (Filterchips) | Detailtabellen | Modell |
|---|---|---|---|---|
| Fahrzeuge | `vehicles.meta` | `vehicleClass` | vehicles.meta, handling.meta | `.yft` |
| Waffen | `CWeaponInfo` aus `weapons*.meta`/`vehicleweapons*.meta`, nur mit Modell; Name über `HumanNameHash` (GXT2) | `Group` | Definition, Komponenten je Anbaupunkt | `.ydr` in `weapons.rpf` |
| Peds | `peds.ymt` (Basis) und `peds.meta` der DLCs; Ped-Typen per Hash aufgelöst | Namenspräfix (`a_` ambient, `s_` service, `ig_` story …) | Definition | `.ydd` (Komponenten), sonst `.yft` mit Ordner (Streamed Peds) |
| Props | Modelle unter `levels/gta5/props/` (Basis und DLC), Archetyp aus den `.ytyp` dort per Namens-Hash | Ordner (`roadside`, `vegetation` …), bei DLC-Archiven das Paket | Archetyp (Größe, Detailabstand) | `.ydr`/`.yft` |

Die Daten liest `openrage_app::assets::catalogue(Kategorie, …)` als gemeinsames
`Asset`; jeder Bereich behält beim Umschalten Liste, Chip und Suche.

### Kategorien in GTA IV

Die Definitionen sind Textdateien neben den Archiven. Das Grundspiel und die Episoden
(`TLAD/`, `TBoGT/`) haben je eigene; was beide definieren, steht für jede Episode einzeln
in der Liste (`EPISODIC_1` ist in jeder eine andere Waffe). Der Filter neben der Suche
wählt Grundspiel oder Episode. Modelle kommen zuerst aus der Episode, dann aus dem
Grundspiel.

| Bereich | Einträge | Klasse (Filterchips) | Detailtabellen | Modell |
|---|---|---|---|---|
| Fahrzeuge | `cars` aus `vehicles.ide`; Name über den Hash des GameName aus `american.gxt` | `Type`; Autos nach Flags und Animationen (`sports`, `van`, `truck`, `bus`) | vehicles.ide, handling.dat (mit den Zusatzzeilen für Boote, Zweiräder, Fluggeräte) | `.wft`, Lack aus `carcols.dat` |
| Waffen | `WeaponInfo.xml`, nur mit Modell; Namen aus einer Tabelle im Code | `group` | WeaponInfo.xml, Modellzeile aus default.ide | `.wdr` |
| Peds | `peds.ide` | Namenspräfix und Typ (`story`, `cutscene`, `gang`, `service` …) | peds.ide, Modelle je Körperteil aus pedVariations.dat | `.wdd`, sonst `.wdr`; Spielfigur aus `playerped.rpf` |
| Props | `.ide` unter `pc/data/maps/props/`, `int_props`, `procobj` und was Peds in der Hand tragen (`default.ide`); ohne LOD-Modelle | Ordner | `.ide` (Größe, Sichtweite) | `.wdr`/`.wft` |

- Die Waffennamen stehen in den Texten des Spiels nur unter Hashes, deren Schlüssel nicht
  bekannt sind. Darum die Tabelle `weapons::NAMES`.
- Welche Fahrzeugfarbe ein Lack nimmt, sagt sein Parameter `matDiffuseColor` (`2, n, n` =
  Farbe n), nicht die Nummer im Shadernamen. `rage_formats::wdr` nennt den Shader darum
  nach der Farbe: `gta_vehicle_paint1` die erste, `…paint2` die zweite, `…paint3` keine.
- Ist die erste Variante eines Körperteils nur ein Platzhalter mit wenigen Punkten
  (`ig_romanw`), zeigt der Modell-Lader die nächste richtige.
- Peds sind mal nach +Y, mal nach -Y gebaut; für das Bild zählt die Richtung der Füße
  (`thumbs::view_of`).
- Die Farbliste einer Episode setzt die des Grundspiels fort (`gta4::car_colours`).
- `TLAD` und `TBoGT` haben je einen `hexer`: die Bilder heißen `tlad_hexer.webp` und
  `tbogt_hexer.webp` (`Source::picture_name`).
- Für GTA IV gibt es kein Bilderpaket. Es wird auch keins angeboten; die Kacheln zeigen das
  Kategoriesymbol, bis die Bilder lokal erzeugt sind („fehlende Bilder erzeugen“).

### Aussehen in GTA V

- **Alpha:** Jeder Shader nennt seinen Durchgang (`drawable::Bucket`). Im undurchsichtigen ist das Alpha des Farbbilds
  keine Deckkraft, sondern etwa das Leuchten der Peds mit `ped_emissive`.
- **Fahrzeuge:** `matDiffuseColor` (Enhanced `DiffuseColor`) ist eine eigene Farbe oder, als (2, n, n), ein Platz der
  Lackierung: 1 Haupt-, 2 Zweitfarbe, 4 Räder, 5 keine, 6 Innenraum, 7 Armaturenbrett (`drawable::PaintLayer`).
- **Waffen:** Ein Alpha von 32 bis 160 wählt die Spalte der Palette, sonst gilt das Bild selbst (`assets/tint.rs`). Dazu
  kommt ein zweiter, breiter Glanz auf dem Metall; im Bild ist seine Stärke nach Augenmaß
  begrenzt (`gpu.rs`), sonst bleichen bunte Waffen aus.
- **Glanz:** Jede Art von Shader liest das Glanzbild anders und rechnet eigene Zahlen hinein (`drawable::Shine`). Bei
  Peds und Waffen ist Rot die Stärke, Grün die Schärfe und Blau nur eine Kennung des Materials; bei Props wählt
  `specMapIntMask` die Kanäle, und Alpha ist die Schärfe. `gpu.rs` rechnet damit wie die Shader des Spiels.
- **Peds:** Der Ordner eines Patches enthält nur geänderte Körperteile; der Rest kommt aus der Version davor.

### Kategorien in GTA VI

Alles kommt aus den Metadaten in den RPF9-Archiven; Schlüssel braucht der Katalog nicht.

| Bereich | Einträge | Klasse (Filterchips) | Detailtabellen | Modell |
|---|---|---|---|---|
| Fahrzeuge | 327: Typ `E59AA857` in `packs.rpf/packs/base/data/vehicles/vehicle_metadata.rpf`; Name aus Hersteller und `gameName` (323 haben einen Text) | `vehicleClass` | Definition, eigene Werte aus `data.rpf/data/vehiclehandling.#mt` | `.#ft`, alle 327 |
| Waffen | 76 von 112: Typ `454C2E3B` in `…/data/weapons/weapon_metadata.rpf`, nur mit Modell; Namen aus `weaponcontent.#mt` | `Group` | Definition, Bauteile je Steckplatz der üblichen Zusammenstellung | `.#dr`/`.#ft` des ersten Elements; der Lader setzt die Bauteile daran |
| Peds | 2714 in `…/data/metapeds.#mt`; 301 mit Namen, 360 mit Anzeigetext | `RelationshipGroup` | Definition | das Kit (`.#kit`), das der Lader zum Menschen oder Tier im ersten Outfit zusammensetzt |
| Props | 23 894 Modelle unter `levels.rpf/levels/americas/props/` ohne grobe Fernversionen, alle mit Archetyp | Ordner (`roadside`, `signs` …) | Archetyp (Größe, Detailabstand) | `.#dr`/`.#ft` |

- **Fahrzeuge** setzt `gta6/vehicles.rs` zusammen. Die Metadaten nennen das grobe Modell (`akane.#ft`); gezeigt wird
  das feinste daneben (`akane_hi.#ft`). Es hat keine Räder: Das Spiel würfelt Felge und Reifen aus Listen. OpenRAGE
  nimmt je Fahrzeugart feste aus `vehicles_wheels.rpf`, so groß wie die einfachen Räder des groben Modells. Welche
  Felge im Bild ist, ist also nicht aus dem Spiel. Der Lack schon: Die Datei des Fahrzeugs in
  `vehicle_metadata.rpf` listet seine Farben mit ihrer Häufigkeit (`assets/gta6/vehicles/colours.rs`). Das Bild
  zeigt eine davon, nach dem Hash des Namens gewählt; die übrigen stehen im 3D-Fenster zur Wahl. Flugzeuge,
  Anhänger und Feuerwehr haben keine Lackflächen im Modell; dort färbt OpenRAGE die Teile, die bei anderen
  Fahrzeugen lackiert sind. **Liveries** sind Aufkleber mit Bild, Farben, Platz und Feldern der Karosserie;
  `assets/gta6/vehicles/liveries.rs` liest sie aus den Vorlagen des Fahrzeugs, `gta6/vehicles/stickers.rs` schneidet
  sie auf die Karosserie zu. Autos und Motorräder erscheinen ohne, alles andere mit der ersten Livery; die übrigen
  stehen im 3D-Fenster zur Wahl, jede mit ihren Farben. Es fehlen Tarnmuster aus dem Tuning. **Anbauten:** Die
  Ladefläche von Pickups, der Aufbau von Lastwagen, Außenbordmotoren und einige Motorradlenker sind eigene Modelle.
  Scheinwerfereinsätze, Dächer, Geschütze und Antennen auch. Die Vorlagen des Fahrzeugs nennen sie mit Knochen und
  Häufigkeit (`assets/gta6/vehicles/fitted.rs`); gezeigt wird das häufigste Teil eines Steckplatzes, wenn das Spiel dort
  öfter etwas anbringt als nichts. Nicht gezeigt werden Rost- und Schmutzschichten (`*_overlay`). **Leuchten:** Das Glas
  hat eine Palette, die sagt, wie viel Licht es schluckt, die Ecke nennt die Spalte (`gta6/glass.rs`): klar vor dem
  Scheinwerfer, rot und orange hinten. Lampen leuchten nicht.
- **Namen:** Die Dateien nennen das meiste nur als Hash. Ein Name erscheint nur, wenn er als
  Text im Spiel steht (Dateinamen, Listen) oder in der Wortliste `assets/gta6/words.rs`
  und sein Hash passt. Sonst steht dort `hash_0E0E822D`.
- **Menschen und Tiere** setzt `gta6/kits.rs` zusammen. `metapeds.#mt` nennt je Ped sein Kit und sein Skelett
  (64-Bit-Hash der Dateinamen), `kitped_definitions.#mt` die Outfits; jedes nennt eine Zusammenstellung des Kits.
  Sie listet Stücke (und andere Zusammenstellungen) mit dem Zustand, in dem sie getragen werden. Was ein Zustand
  nicht sagt (Modell, Bild, Farbe), sagt der Zustand `base`, sonst das Elternstück. Gezeigt wird das erste Outfit.
  2397 der 2453 Menschen nutzen `ambient_malebody` oder `ambient_femalebody`; das Skelett steht in der Zeile `body`.
- **Farben der Stücke:** Haut, Augen, Tiere und manche Schuhe haben ein Bild. Schmuck, Uhren und manche Tiere haben
  eine Maske, auf die drei Farben aus den Paletten in `settings.#mt` kommen. Die Rechenregel dafür steht nicht in den
  Dateien; sie ist an den Durchschnittsfarben geprüft, die einige Stücke zusätzlich haben. Den meisten Stoff färbt das
  Spiel selbst aus Materialien: Das Stück nennt einen Materialsatz (`E13EBAF8`) in `data/pedgarmentpresets_v2.#mt`, der
  wie bei den Waffen acht Plätze färbt (`gta6/surfaces.rs`). Nennt das Kit auch eine Durchschnittsfarbe und liegt
  die Farbe des ersten Platzes weit daneben, gilt der Durchschnitt; die Grenze ist gewählt, nicht aus dem Spiel. Was
  keins von beiden hat (19 Stücke in 2713 ersten Outfits), ist neutral grau. **Muster** (Tarnung, Blumen, Streifen)
  nennt der Satz oder sein Material als Bild, das sich über den Platz wiederholt (`gta6/patterns.rs`); Aufdrucke und
  Abnutzung fehlen. Wie matt ein Stoff ist, steht nicht in seinem Bild; alle sind gleich matt, auch Leder. Der Wert
  ist gewählt.
- **Verdeckte Haut:** Körper und Kleidung sind in Segmente geteilt (Rot der dritten Eckfarbe). Ein Stück sagt je Art von
  Modell, welche Segmente es verdeckt; die lässt der Lader weg, wie das Spiel. Oberteile haben selbst keine Segmente:
  Ein Hemd unter einer Jacke kann durchstechen. Bei drei Peds ist das erste Outfit nur eine unsichtbare Fläche,
  dann gilt das nächste; hat ein Ped nur diese Fläche, gibt es kein Bild, sondern eine Meldung.
- **Keine Haare:** Haare, Brauen, Wimpern und Fell sind in den Modellen nur Platzhalter aus einem Dreieck. Sie
  werden weggelassen, Menschen sind darum kahl. Auch die Körpergröße je Outfit wird nicht angewendet.
- **Waffen** setzt `gta6/guns.rs` zusammen. Jeder Steckplatz der üblichen Zusammenstellung nennt seine Bauteile mit
  einer Bedingung; erfüllt wird sie durch die erste Ausstattung des Gegenstands, also die Waffe ab Werk. Der erste
  Knochen eines Bauteils (`AAP_Barrel`) sitzt auf dem gleichnamigen (`WAP_Barrel`) eines anderen. Bei 52 der 74
  Modelle gibt es Bauteile, 371 von 378 haben einen Platz. Ohne passenden Knochen bleiben weg: das Zielfernrohr
  `w_at_optic_scope_03` dreier Gewehre, drei Visierteile und die Rakete des Hauners. Wo das Spiel ein Bauteil würfelt (Flasche und
  Etikett des Molotows), steht das erste. Die Metadaten nennen die groben Modelle; gezeigt werden die feinsten daneben
  (`w_me_knuckle_01_hi.#dr`).
  Patronen und der Zubringer im Magazin werden nicht gezeigt.
- **Farbe der Waffen** (`gta6/surfaces.rs`): Die Bauteile haben kein Farbbild. Jede Ecke sagt, zu welchem von acht
  Materialplätzen sie gehört: das Grün ihrer Schattierung ist 2, 6 … 30, Platz = Grün / 4. Dasselbe sagt je Pixel das
  Rot eines Bildes des Shaders (Parameter `8ADB8480`); 724 von 805 Modellen nennen aber eines, das in keinem
  Texturpool steht, dann zählen die Ecken. Welcher Materialsatz die Plätze füllt, steht am Element in
  `weapon_metadata.rpf` (`72F5E33E`); genommen wird das Element, das die Waffe ab Werk hat. Sätze und Materialien
  stehen in `data/weapon_surface_presets.#mt`: ein Satz nennt je Platz ein Material und kann dessen Farbe ersetzen.
  Gezeigt wird die Oberflächenfarbe (`F574261B`, Ebene 0), gespeichert ABGR (nur so ist die Leuchtpistole orange).
  Abnutzung, Glanz und die übrigen Ebenen fehlen; was sie bedeuten, sagen die Dateien nicht. Bauteile ohne
  Materialsatz erscheinen in der einen Farbe der groben Fernversion, die am Grundteil hängt und sonst ausgeblendet
  ist. Einen Anzeigenamen verknüpfen die Dateien nicht.
- **Farben der Props** (auch der Props unter den Waffen, etwa Volleyball): Wie in RDR2 ist ihr Farbbild nur eine
  helle Schattierung; die Farbe kommt aus einer Palette (Parameter `2c8d7182`, Schlüssel = `hash64` von
  `<modell>_pal`). Sie steckt im Modell selbst, in der Liste der Shadergruppe (Aufbau in
  `docs/scarlett-engine-notes.md`). Der Platz ist das Blau der Eck-Schattierung, die Zeile sagt die Karte je Objekt
  (`tintValue`). Vorschau und Export zeigen die erste Zeile; im 3D-Fenster stehen die anderen in der Liste der
  Lackierungen als „Colour 2“, „Colour 3“, … Zeilen, die gleich aussehen, kommen nur einmal vor.
  In GTA V ist es bei Shadern mit `_tnt` im Namen genauso (Rampen, Röhren und Neonteile der Rennen, Mülltonnen, …):
  Die Palette ist dort eine Textur (`…_pal`, Parameter `TintPaletteSampler`,
  in Enhanced `TintPaletteTex`), der Platz das Blau der Eckfarbe
  (`assets/tint.rs`). Bäume nehmen eine zweite Eckfarbe, die nicht gelesen wird; sie behalten ihr Bild.
  Ist die erste Zeile ganz schwarz (Pfeile und Blöcke der Rennen), beginnt die Vorschau mit der ersten sichtbaren.
  Die Karte zeigt jedes Objekt in der Zeile, die es nennt (`tintValue`, `world/colours.rs`).
- **Handling:** Viele Einträge bauen auf einem anderen auf (Zeile `parent`). Gezeigt werden nur die
  Werte, die der Eintrag selbst hat.
- **Aus für GTA VI:** Bilderpaket (Bilder entstehen lokal), Kleidung, Fahrzeug-Mods und das
  Mod-Abzeichen (`Source::mods`).
- **Nicht enthalten:** Modelle der Inhaltspakete (`pack/…`). Dort liegen vor allem Gelände und
  Schiffsteile; ihre Ordner haben keine Namen, an denen man Props erkennen könnte.
- **Lesezeit** (Release-Build, 8 Threads, Rechner durch andere Arbeit ausgelastet): erster Zugriff
  aufs Spiel 5 s, danach Fahrzeuge 17 s, Waffen 2,4 s, Peds 0,5 s, Props 4,7 s; höchstens 1 GB
  Arbeitsspeicher samt geladener Modelle. Bei den Fahrzeugen kostet vor allem das Öffnen der
  Modellarchive: Der Archivleser sucht darin die Namen noch unbenannter Dateien. Ohne die Namensliste
  aus dem Suchindex dauern auch die anderen Bereiche deutlich länger.
- **Prüfen am echten Spiel:** Test `gta6_game_gives_assets_whose_models_load` (`--ignored`, `OPENRAGE_GAME_DIR`).

### Kategorien in RDR2

Alles kommt aus den Archiven, gelesen in der Reihenfolge des Spiels (Grundspiel, Updates, Patchpakete; das Letzte
gilt). Die Metadaten haben die Form von GTA V, darum benutzen Fahrzeuge, Peds und Props dessen Leser.

| Bereich | Einträge | Klasse (Filterchips) | Detailtabellen | Modell |
|---|---|---|---|---|
| Fahrzeuge | `…/levels/rdr3/vehicles.meta` ohne den Platzhalter `steamerDummy` | `vehicleClass`, bei Booten und Zügen der `type` | vehicles.meta, handling.meta | `.yft` in `vehicles.rpf` |
| Waffen | Gegenstände der Gruppe `weapon` aus `catalog_sp.ymt` und `catalog_mp.ymt`, nur mit Modell | `Group` aus `weapons.ymt`, sonst aus dem Modellnamen | Definition, Bauteile je Anbaupunkt | `.ydr`/`.yft` in `weapons.rpf`, einige unter den Props und in den DLC-Paketen |
| Peds | 1982 in `metapeds.ymt`, Menschen und Tiere | Namenspräfix wie in GTA V, dazu `horse` | Definition | die Outfit-Datei (`.ymt`), die der Lader zum ersten Outfit zusammensetzt; das Skelett steht in der Zeile `body` |
| Props | Modelle unter `levels/rdr3/props/` ohne Hilfsmodelle (Materialproben, Maßklötze, Kollisionsformen) | Ordner | Archetyp (Größe, Detailabstand) | `.ydr`/`.yft` |

- **Namen:** Anzeigetexte stehen in `american_rel.rpf/global.yldb`. Fahrzeuge haben keinen. Von den Peds haben ihn
  vor allem die Pferde (die Rasse). Die Namen der Waffen nennt das Spiel meist nur als Hash; sie kommen aus Listen, in
  denen es sie ausschreibt (`loadouts.meta` …), sonst steht dort `hash_DC566A38`.
- **Waffen** setzt `rdr2/guns.rs` zusammen: `weapons.ymt` nennt je Anbaupunkt die Bauteile und welche ab Werk daran
  sind, der Gegenstandskatalog deren Modell. Mehrere Waffen teilen ein Modell und haben andere Bauteile; der
  Asset-Explorer zeigt die der gewählten Waffe, der Datei-Explorer die der Waffe mit den meisten. Waffen, die nur das
  Onlinespiel hat, stehen nicht in `weapons.ymt`: Bei ihnen zählt der Name der Modelle (`…_grip1`).
- **Material der Waffen** (`rdr2/finish.rs`): Die Modelle haben nur graue Bilder. Das Grün der Vertexfarbe ist die Nummer
  des Abschnitts (Rahmen, Griff, Lauf …), und die Definition der Waffe nennt für jeden Abschnitt ein Material und die
  Palettenzeile des Holzes. Farbe, Rauheit, Metallanteil und Abnutzung der Materialien stehen in der
  `PBRSurfaceLibrary`. Die Waffen des Onlinespiels sind in Dateien definiert, von denen nur ein Hash bekannt ist; sie
  werden am Typ ihres Inhalts erkannt.
- **Glanz** (`drawable/surface.rs`, `Shine`): Das Bild `…_ma` sagt je Pixel, wie metallisch, rau und stoffartig eine
  Fläche ist und wie viel Licht ihre Vertiefungen bekommen. Die Shader der Peds und Pferde haben die Kanäle anders
  belegt als alle anderen. Welches Bild ein Kleidungsstück hat, sagt das Outfit (`material`, der Name ohne den letzten
  Buchstaben). Bei bemalten Fahrzeugen ist das Bild nur eine Mischung zwischen zwei Werten: `carvariations.ymt` nennt für
  Lack und abgenutzte Stellen jedes Abschnitts ein Material, `carcols.ymt` listet sie auf.
- **Verzeichnisse vor Bildern:** Welche Textur wo liegt und welche Teile ein Ped hat, steht in zwei Verzeichnissen,
  die OpenRAGE einmal aus dem Spiel liest. `Source::prepare` stellt sie fertig, bevor das erste Bild entsteht. Die
  Datei `thumbs/rdr2/look` hält fest, mit welchen die Bilder gemacht sind; mit anderen entstehen sie neu.
- **Archive und Texturen bleiben offen:** höchstens 256 Archive (`rdr2/files.rs`) und 64 MB Wörterbücher mit
  Texturen bis 1024 Pixel (`models/kept.rs`). Im 3D-Fenster haben die Texturen ihre volle Größe.

### Spiele mit und ohne Katalog

`openrage_app::assets::Game` nennt die Spiele mit Katalog. Jedes hat ein eigenes Modul
(`assets/gta5.rs`, `assets/gta4.rs`, `assets/gta6.rs`), das `assets::game::Source` umsetzt: Kurzname für
Bildpfade und Einstellungen, Erkennung des Ordners, Katalog, Modell laden, DLC oder Episode
einer Datei, Bildname und ob es ein Bilderpaket gibt. Seiten, Bilder, Pakete und Caches
fragen nur das Spiel und halten die Spiele über den Kurznamen getrennt.

Ein weiteres Spiel braucht:

1. ein Modul mit seinem `Source`,
2. eine Variante in `Game`, den Eintrag in `Game::ALL` und den Zweig in `Game::source`,
3. die Titel seiner Detailtabellen in `asset-meta-title()`/`asset-extra-title()` (`main.slint`).

Für alle anderen Spiele (RDR2) blendet die Seitennavigation die
Gruppe *Assets* ganz aus, statt sie ausgegraut zu zeigen. Ist beim Öffnen eines
solchen Spiels gerade ein Asset-Bereich offen, wechselt die Seite in den File
Explorer. Wird ein Asset-Bereich trotzdem aufgerufen (etwa über
`OPENRAGE_SECTION` im Debug-Build), zeigt die Seite einen Hinweis mit den
unterstützten Spielen.

## 3. Vorschaubilder

**Entscheidung (Maintainer):** Die Vorschaubilder kommen als Bilderpaket je Spiel aus den
Releases von [openRAGE-org/openrage-thumbnails](https://github.com/openRAGE-org/openrage-thumbnails),
nicht mehr aus dem Programm. Es sind Abbildungen, keine Kopien der Modelle. Zur Laufzeit
wird nichts gerendert.

- Beim ersten Öffnen der Asset-Ansicht eines Spiels fragt ein Hinweis einmal, ob das Paket
  heruntergeladen werden darf („Bilder herunterladen“ / „Nein, danke“). Die Antwort steht in
  `settings.conf` (`thumb_pack=gta5:on|off`). Vor dem Ja fragt OpenRAGE GitHub nichts.
- Mit Ja sucht OpenRAGE einmal je Programmstart das neueste Release `<spiel>-<datum>` mit
  `<spiel>.zip` und `SHA256SUMS.txt` und lädt es, wenn es neuer ist als das vorhandene
  (`assets::packs`). Das Zip wird gegen die Prüfsumme und auf seinen Inhalt geprüft (nur
  `<spiel>/<kategorie>/<name>.webp`) und liegt als eine Datei in
  `~/.cache/openrage/thumb-packs/<spiel>.zip`; die Bilder werden direkt daraus gelesen.
- Wie ein neues Paket entsteht (rendern, `tools/pack.py`, Pull Request mit Link, Release
  per Workflow), steht in der CONTRIBUTING.md jenes Repos.

- `openrage-gui --thumbs <ordner> [--only <name>]… [--missing]` rendert ohne Fenster
  alle Fahrzeuge des eingestellten Spiels (GTA V oder GTA IV) mit dem GPU-Renderer (wgpu) im
  Studiolicht: Haupt-, Füll- und Kantenlicht, Glanzlichter, Spiegelung eines Studios
  (Softboxen) mit Fresnel auf Lack und Glas, filmische Tonkurve. Die Kamera schaut von
  vorne links, das Bild wird auf das Modell zugeschnitten (256×192, verlustfreies WebP).
  GTA V: 935 Fahrzeuge in rund vier Minuten.
- **Lack:** Farbliste aus `carcols.ymt` (`<Colors>`), Farbkombinationen je Fahrzeug aus
  `carvariations`. Gewählt wird eine Kombination nach dem Hash des Namens, damit die
  Bilder abwechseln, bevorzugt nicht fast schwarz. Primärfarbe auf `vehicle_paint*`,
  Sekundärfarbe auf `vehicle_paint2*`.
- `tools/pack.py <ordner> --game gta5 --quality 85` im Bilderpaket-Repo schreibt sie
  verlustbehaftet in `gta5.zip` (Stand Dezember 2026: 2122 Bilder, etwa 16 MB). Fehlt ein
  Bild, zeigt die Kachel das Kategoriesymbol.
- Waffen werden von der Seite, Peds fast von vorn aufgenommen. `--thumbs` erzeugt ohne
  `--category` Fahrzeuge, Waffen und Peds; `--category props` die Props (rund 14 600,
  daher nicht im Paket).
- Nach einem Spiel-Update (und für die Props): Der Asset Explorer zählt die gezeigten
  Einträge ohne Bild (also nach Filterchip und Suche) und bietet
  „{n} fehlende Bilder erzeugen“ an. Das rendert nur diese, im Hintergrund und abbrechbar,
  nach `~/.cache/openrage/thumbs/`. Der Cache hat Vorrang vor dem Bilderpaket.
- Felgen nehmen die Felgenfarbe der Kombination (Index 3), Innenraum und Armaturen die
  Indizes 4 und 5. Fehlende Texturen holt der Loader aus `vehshare_worn`, `vehshare_army`
  und `vehshare_truck` (Tarnmuster, abgenutzter Lack).
- Texturen erbt ein Fahrzeug über seinen `txdName` und die `txdRelationships` aus
  vehicles.meta (z. B. Reever → `vehicles_biker_shared`). Ist die Livery-Ebene leer
  (`blank`) oder fehlt ihr Bild, kommt die erste Livery aus den Mod-Teilen (`…_livery1`).
  Beides macht der gemeinsame Modell-Lader (`models::livery`), also auch der Viewer und
  die CLI; der Index entsteht mit dem der Mod-Teile (`vehicle_mods`).
- GTA IV: Schilder, Aufkleber und Rost liegen als zweite Lackebene (`TextureSampler2` von
  `gta_vehicle_paint3`, zweiter UV-Satz) auf dem Lack. Gibt es mehrere (`mule_sign_1` bis
  `_4`), wählt das Spiel eines für das ganze Fahrzeug; gezeigt wird das erste, die übrigen
  stehen in der Livery-Auswahl des Viewers.
- GTA IV: Anbauteile (`extra_1` bis `extra_10`: Firmentafeln, Dächer, Spoiler) liegen alle in
  der Karosserie, oft mehrere an derselben Stelle. Welche das Spiel zusammen zeigt, sagen die
  `ext_`-Angaben in `vehicles.ide`; gezeigt wird eine erlaubte Auswahl (`models::extras`, bei
  Lieferwagen eine Firmentafel). Im Viewer lassen sich alle unter „Parts“ (Gruppe „Extras“)
  schalten; ein glTF-Export enthält die gezeigten, jedes als eigenes Objekt. Ohne Auswahl
  (`openrage model --export`, `extract --as glb`) sind es alle; `--extras 1,5` wählt aus. Ein
  OBJ-Export enthält immer alle.
- GTA V: dieselben Anbauteile (`extra_1` bis `extra_12`) stehen auch dort unter „Parts“;
  anfangs sind alle an.
- Hat ein Fahrzeug in allen Paketen nur ein Platzhaltermodell (wenige Dreiecke), gibt es
  kein Bild; die Kachel zeigt das Symbol.
- Gemoddete Assets: Beim Öffnen einer Asset-Seite vergleicht OpenRAGE im Hintergrund den
  `mods`-Ordner mit dem Spiel (`rage_mods::list_changes`, schnell, nur wenn sich der Ordner
  geändert hat). Ein Asset gilt als gemoddet, wenn ein geändertes Modell oder eine Textur
  seinen Namen trägt (`adder.yft`, `adder_hi.yft`, `adder+hi.ytd`), ein Ordner seines Namens
  (Peds) oder ein ganzes Archiv um sein Modell neu ist (`assets::modded`). Die Kachel
  bekommt das Abzeichen „Mod“; die Details bieten „Neu rendern“, die Kopfzeile alle
  gezeigten gemoddeten Assets ohne aktuelles Bild. Diese Bilder liegen in
  `~/.cache/openrage/thumbs/modded/` und gelten nur, solange der Mod da ist; ist der Mod
  neuer als das Bild, wird es wieder angeboten. Die Bilder des Pakets werden nie ersetzt: „Zurück zum Original“ legt das Mod-Bild beiseite
  (`….webp.parked`), „Bild mit Mod“ holt es zurück; solange das Original gewählt ist, bietet
  die Kopfzeile das Asset nicht zum Neu-Rendern an.
- Dateien in den Details: Dateiname, darunter der Ordner gedämpft und in der Mitte gekürzt
  (`update/…/gta5/vehicles`); der ganze Pfad im Tooltip, Knöpfe zum Kopieren und für
  „Im Datei-Explorer zeigen“.
- Offen: Schatten auf dem Boden.

## 4. Reihenfolge

1. Seitennavigation mit Bereichsumschaltung; File Explorer unverändert darin.
2. Asset-Explorer-Gerüst: Raster, Filterchips, Detailspalte, Platzhaltersymbole.
3. Fahrzeuge für GTA V: `vehicles.meta` + `handling.meta` lesen, Detailansicht.
4. Vorschaubilder (`openrage-gui --thumbs`, Bilderpaket je Spiel) und Cache; Anzeige der Bilder.
5. ModHub-Bereich mit den vorhandenen Mod-Funktionen.
6. Weitere Kategorien (Waffen, Peds, Props) – GTA V, GTA IV, GTA VI und RDR2 erledigt.
7. Später: Fahrzeug-Mods, Ped-Komponenten; Mod Store.
