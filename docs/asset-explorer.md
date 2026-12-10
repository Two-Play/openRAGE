# Seitennavigation und Asset Explorer: Entwurf

Status: Schritte 1–4 gebaut (Navigation, ModHub-Seite, GTA-V-Fahrzeuge mit Bildern, Lack und Detailansicht).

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
| Fahrzeuge | `vehicles.meta` (Modell, Anzeigename, Klasse, Hersteller), `handling.meta`, `carcols.meta`/`carvariations.meta` (Liveries, Mods); Modelle `*.yft` in `vehicles.rpf` + DLC-Packs | `vehicles.meta`/`handling.meta` (PSO/RBF) | `vehicles.ide`, `handling.dat` (Text) | noch offen, über RPF9-Namen |
| Waffen | `weapons*.meta`, `weaponcomponents.meta`, `weaponarchetypes.meta` | `weapons.meta` | `weaponinfo.xml` | offen |
| Peds | `peds.meta`, Komponenten aus `*.ymt` | `peds.meta` | `peds.ide` | offen |
| Props | Archetypen aus `*.ytyp` | `*.ytyp` | `*.ide` | offen |

DLC-Packs überschreiben Basisdaten: Reihenfolge wie im Spiel (`dlclist.xml`,
`update.rpf` zuletzt). Der Index (`rage-index`) liefert die Fundstellen, damit nicht
bei jedem Start alle Archive gelesen werden.

## 3. Vorschaubilder

**Entscheidung (Maintainer):** Die Vorschaubilder werden mit OpenRAGE ausgeliefert.
Es sind Abbildungen, keine Kopien der Modelle. Zur Laufzeit wird nichts gerendert.

- `openrage-gui --thumbs <ordner> [--only <name>]… [--missing]` rendert ohne Fenster
  alle Fahrzeuge des eingestellten GTA-V-Spiels mit dem GPU-Renderer (wgpu) im
  Studiolicht: Haupt-, Füll- und Kantenlicht, Glanzlichter, Spiegelung eines Studios
  (Softboxen) mit Fresnel auf Lack und Glas, filmische Tonkurve. Die Kamera schaut von
  vorne links, das Bild wird auf das Modell zugeschnitten (256×192, verlustfreies WebP).
  GTA V: 935 Fahrzeuge in rund vier Minuten.
- **Lack:** Farbliste aus `carcols.ymt` (`<Colors>`), Farbkombinationen je Fahrzeug aus
  `carvariations`. Gewählt wird eine Kombination nach dem Hash des Namens, damit die
  Bilder abwechseln, bevorzugt nicht fast schwarz. Primärfarbe auf `vehicle_paint*`,
  Sekundärfarbe auf `vehicle_paint2*`.
- `python3 dev/pack-thumbs.py <ordner>` schreibt sie verlustbehaftet (WebP, Qualität 85)
  nach `crates/openrage-gui/thumbs/`: 935 Bilder, etwa 6,4 MB. Der Build bettet den Ordner
  ein. Fehlt ein Bild, zeigt die Kachel das Kategoriesymbol.
- Nach einem Spiel-Update: Der Asset Explorer zählt Fahrzeuge ohne Bild und bietet
  „{n} fehlende Bilder erzeugen“ an. Das rendert nur diese, im Hintergrund und abbrechbar,
  nach `~/.cache/openrage/thumbs/`. Der Cache hat Vorrang vor den eingebetteten Bildern.
- Felgen nehmen die Felgenfarbe der Kombination (Index 3), Innenraum und Armaturen die
  Indizes 4 und 5. Fehlende Texturen holt der Loader aus `vehshare_worn`, `vehshare_army`
  und `vehshare_truck` (Tarnmuster, abgenutzter Lack).
- Texturen erbt ein Fahrzeug über seinen `txdName` und die `txdRelationships` aus
  vehicles.meta (z. B. Reever → `vehicles_biker_shared`). Ist die Livery-Ebene leer
  (`blank`) oder fehlt ihr Bild, kommt die erste Livery aus den Mod-Teilen (`…_livery1`).
  Beides macht der gemeinsame Modell-Lader (`models::livery`), also auch der Viewer und
  die CLI; der Index entsteht mit dem der Mod-Teile (`vehicle_mods`).
- Hat ein Fahrzeug in allen Paketen nur ein Platzhaltermodell (wenige Dreiecke), gibt es
  kein Bild; die Kachel zeigt das Symbol.
- Offen: Schatten auf dem Boden.
  auf dem Boden.

## 4. Reihenfolge

1. Seitennavigation mit Bereichsumschaltung; File Explorer unverändert darin.
2. Asset-Explorer-Gerüst: Raster, Filterchips, Detailspalte, Platzhaltersymbole.
3. Fahrzeuge für GTA V: `vehicles.meta` + `handling.meta` lesen, Detailansicht.
4. Vorschaubilder (`openrage-gui --thumbs`, `dev/pack-thumbs.py`) und Cache; Anzeige der Bilder.
5. ModHub-Bereich mit den vorhandenen Mod-Funktionen.
6. Weitere Kategorien (Waffen, Peds, Props) und Spiele.
7. Später: Fahrzeug-Mods, Liveries, Ped-Komponenten; Mod Store.
