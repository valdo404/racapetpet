# racapetpet — PLAN

Objectif : deux pipelines Rust, **Mermaid → draw.io** et **PlantUML → draw.io**, produisant des
fichiers `.drawio` dont les formes et les liens sont **natifs et éditables**, avec repli sur une
image SVG (source embarquée) pour les types non pris en charge.

Principe directeur : réutiliser l'existant (crates Rust, forkées si besoin), ne réécrire que ce
qui manque.

---

## 1. État de l'art (exploration du 2026-12-08)

### 1.1 Format cible : draw.io

- Fichier `.drawio` = XML `mxfile > diagram > mxGraphModel > root > mxCell*`.
  Cellule 0 = racine, cellule 1 = calque par défaut ; un sommet = `mxCell vertex="1"` +
  `mxGeometry x y width height` ; un lien = `mxCell edge="1" source target` + `mxGeometry
  relative="1"` (+ `Array as="points"` pour les coudes). Le style est une chaîne `k=v;k=v;`.
  Le contenu de `<diagram>` peut être compressé (deflate brut + base64 + URI-encoding) : on
  écrira **non compressé** par défaut (diffable), compressé en option.
- Pas de spécification formelle : la référence est le code (`mxCodec`, `mxGraphModel`) et les
  bibliothèques de formes de draw.io (`Sidebar-UML25.js`, `Sidebar-ER.js`, `Sidebar-C4.js`,
  `Sidebar-Flowchart.js`) qui donnent les styles « canoniques » à reproduire.
- **draw.io v32 embarque ses propres convertisseurs** : `js/mermaid/drawio-mermaid.min.js`
  (`mxMermaidToDrawio`) et `js/plantuml/drawio-plantuml.min.js` (`mxPlantUmlToDrawio`,
  parseurs activity, class, component, sequence, state, usecase, C4, archimate, gantt,
  mindmap, wbs, timing…). Sources non publiques (dépôts `jgraph/drawio-mermaid` /
  `drawio-plantuml` inaccessibles), mais le JS minifié est sous Apache-2.0 dans `jgraph/drawio`.
  Ils stockent la source dans les attributs `mermaidData` / `plantUmlData` pour la ré-édition :
  **on reprendra cette convention** pour que draw.io puisse rouvrir la source.
  → Ces convertisseurs serviront d'**oracle** de tests (cf. §5).

### 1.2 Mermaid en Rust

| Crate | Licence | Intérêt |
|---|---|---|
| **merman** (`merman-core`, `merman-render-core`, `merman-cli`) 0.12.2 | MIT/Apache-2.0 | Parseur + modèle sémantique + layout (dagre via `dugong`, ELK optionnel) pour 34 familles dont flowchart, sequence, class, state, er, c4. Cible Mermaid **12.4.1**. Expose `LayoutNode` / `LayoutCluster` / `LayoutEdge` avec coordonnées et une sortie `LayoutJson`. Utilisé par Zed. **→ base retenue.** |
| `dugong` / `dugong-graphlib` | MIT/Apache-2.0 | Port de dagre, réutilisable pour nos propres layouts. |
| `tree-sitter-mermaid` | MIT | Grammaire tolérante (éditeurs) ; utile en secours. |
| `mermaid-rs-renderer`, `flowmaid` (GPL), `mermaid-svg` | divers | Rendu SVG seulement, pas de modèle positionné exploitable. |

### 1.3 PlantUML en Rust

| Crate | Licence | Intérêt |
|---|---|---|
| **plantuml-rs** (`plantuml-core`) 0.6.0 | MIT (+ `graphviz-pure` EPL-2.0, feature `graphviz`) | Port fidèle du Java PlantUML : sequence, class/object/description (component, usecase, deployment), state, activity (swimlanes), C4 via la stdlib embarquée, etc. 736/846 fixtures au seuil de fidélité. Modules tous publics ; positions disponibles après layout (`svek::SvekNode::min_x`…). API instable avant 1.0. **→ base retenue, en fork.** |
| `puml` 0.2.6 | MIT | Architecture propre (AST → `NormalizedDocument` → `Scene`), 25+ familles dont C4. Plus jeune. **→ plan B.** |
| `plantuml-little`, `pumlsvg`, `mdbook-plantuml`, `plantuml-server-client-rs` | divers | SVG uniquement ou client serveur Java : inutilisables pour du natif. |

Il n'existe pas de grammaire formelle PlantUML : la référence est le code Java (classes `Command*`
à base de regex).

### 1.4 Spécifications ajoutées en submodules (`specs/`, shallow)

| Chemin | Dépôt | Version épinglée | Usage |
|---|---|---|---|
| `specs/plantuml` | plantuml/plantuml | `v1.2026.10` | Implémentation de référence (commandes, skinparams, stdlib). |
| `specs/mermaid` | mermaid-js/mermaid | `mermaid@12.4.1` | 38 grammaires jison/langium, docs, exemples ; aligné sur merman. |
| `specs/drawio` | jgraph/drawio | `v32.8.2` | Bibliothèques de formes/styles + convertisseurs oracles. |
| `specs/mxgraph` | jgraph/mxgraph | `master` (archivé) | Modèle et codec XML (`mxCodec`, `mxGeometry`, styles). |

`git submodule update --init --depth 1` pour les récupérer.

---

## 2. Décisions (validées)

1. **Sortie** : cellules draw.io natives ; repli = cellule `shape=image` (SVG data-URI rendu par
   merman / plantuml-rs) + source dans `mermaidData` / `plantUmlData`.
2. **Mermaid** : merman en dépendance crates.io épinglée ; fork seulement si une API manque.
3. **PlantUML** : fork de plantuml-rs (`valdo404/plantuml-rs`), dépendance git épinglée par
   commit. Les ajouts nécessaires (accès au modèle positionné) sont faits dans le fork et
   proposés en amont.
4. **Périmètre MVP** : flowchart/activity, sequence, class, state, ER, component/usecase, **C4**.
5. **Oracle** : les convertisseurs JS de draw.io servent de référence dans les tests.
6. **Formes libres** : rien ne doit tomber silencieusement en rectangle ; toute forme ou
   tout élément non sémantique reste fidèle visuellement et éditable (§3.6).
7. **Interop Mermaid ↔ PlantUML** (après le MVP) : l'IR porte la sémantique indépendamment
   de la géométrie, pour pouvoir réémettre du texte source (§3.7).

---

## 3. Architecture

Workspace Cargo :

```
crates/
  racapetpet-ir        # IR commun : sémantique + layout optionnel
  racapetpet-svg       # SVG -> formes libres / primitives (stencils, images)
  racapetpet-drawio    # IR -> mxfile (quick-xml), styles, compression, repli image
  racapetpet-mermaid   # merman -> IR
  racapetpet-plantuml  # fork plantuml-rs -> IR
  racapetpet-cli       # binaire `racapetpet`
tests/fixtures/{mermaid,plantuml}/   # entrées + .drawio attendus (insta)
specs/                                 # submodules
```

### 3.1 IR (`racapetpet-ir`)

Indépendant de la source et de draw.io :

- Deux faces par élément : **sémantique libre** (`Semantics { kind, stereotypes,
  properties }`) et **dessin** (`shape`, `bounds`, `style`, `detail`).
  - `Kind` : nom pointé à vocabulaire ouvert (`flow.node`, `uml.class`, `seq.message`,
    `c4.container`, `custom.…`) ; `kinds` liste ceux émis par nos front ends, sans être
    limitatif.
  - `properties` : `Value` typées (texte, nombre, booléen, liste, map). Les champs du modèle
    source sans correspondance explicite sont conservés sous leur nom d'origine (icône,
    lien, tooltip, `classDef`…) ; les détails de rendu (`domId`, `look`…) sont écartés.
  - Séquence ordonnée : `order` sur participants et messages, fragments reconstruits du flux
    de messages (`operator`, `conditions`, fragment parent), `fragment`/`operand` sur chaque
    élément contenu, numérotation `autonumber`.
- `Diagram { kind, title, nodes, edges, source, properties }` ; `kind` : flowchart,
  sequence, class, state, ER, component, C4.
- `Node { id, parent, shape, label, bounds, style, detail, semantics }` :
  - `Shape` : formes flowchart, plus formes sémantiques `Compartments` (classe/entité),
    `Lifeline { kind: box/actor/boundary/control/entity, header }`, `Activation`, `Frame`,
    `Separator`, `Note`, `FinalState`, `ForkBar`, `C4 { kind, external }`, `C4Boundary`,
    et `Custom { name, styles par back end, outline vectoriel }` pour toute autre forme.
    Conteneurs : `Container`, `Lifeline`, `C4Boundary`.
  - `Detail` : `Compartments { stereotype, sections: [[TextLine{gras, italique, souligné}]] }`
    ou `C4 { type_label, technology, description }`.
- `Edge { id, source, target, waypoints, label, source_label, target_label, tail, head,
  line, curved, label_above, style, semantics }` ; flèches incluant losanges, cercles, croix et
  cardinalités ER (`ErOne`, `ErZeroOrOne`, `ErOneOrMore`, `ErZeroOrMore`).
- `Style::extra` : entrées brutes par back end (`drawio` → `strokeColor=none`…).
- Coordonnées en px, origine en haut à gauche, comme draw.io.

Côté draw.io, la sémantique devient des données de cellule (`<object kind="uml.class"
attributes="[…]" …>`, visibles et éditables via « Edit Data » ; `link`/`tooltip` gardent leur
sens natif) ; les propriétés du diagramme vont sur la cellule racine. `Options::semantics`
les désactive.

### 3.2 Écrivain draw.io (`racapetpet-drawio`)

- Table de correspondance `NodeKind → style draw.io`, calquée sur les bibliothèques de
  `specs/drawio` (UML25, ER, C4, Flowchart) pour que le résultat ressemble à un dessin fait
  à la main dans draw.io.
- Classes UML : `swimlane` + enfants `text` par attribut/méthode (convention draw.io).
- ER : `shape=table` / `tableRow` ; liens `ERmandOne`, `ERmany`… pour les cardinalités.
- Séquence : `umlLifeline`, `umlActor`, `umlFrame` pour les fragments, messages en edges
  ancrés sur la lifeline.
- C4 : styles `c4` de `Sidebar-C4.js` (Person, System, Container, Component, Boundary).
- IDs stables et déterministes (dérivés des identifiants source) → sorties diffables.
- Options : compression, page multiple (une `<diagram>` par diagramme source), repli image.

### 3.3 Mermaid (`racapetpet-mermaid`)

merman → modèle sémantique (`merman-core`) + layout (`merman-render-core` :
`LayoutNode`/`LayoutEdge`/`LayoutCluster`) → IR. Le sémantique donne les types et
étiquettes, le layout les positions ; les deux sont joints par id.

Spike validé (merman-cli 0.12.2, `parse` / `layout`) :
- `layout` d'un flowchart renvoie `nodes` (clusters inclus, `is_cluster`), `shapeGeometries`
  (forme, bornes, zone d'étiquette), `edges` (`from`/`to`, `points`, étiquettes de milieu et
  d'extrémités, marqueurs, `stroke_dasharray`), `clusters`, `bounds`.
- **Les `x`/`y` des nœuds sont des centres** → conversion en coin haut-gauche pour draw.io.
- `sequence` expose aussi `nodes`/`edges`/`clusters`/`bounds` positionnés.
- `parse` donne le modèle sémantique (type de flèche, `stroke`, `classDefs`, `style`…).
On utilise la bibliothèque (`RenderRequest::layout_snapshot`, mesure de texte déterministe) :
merman garde ses structures typées privées et documente ce snapshot JSON comme interface ; on
n'en désérialise que les champs utiles.

Bilan M1 (flowchart) :
- Formes Mermaid de la syntaxe classique et la plupart des `@{ shape }` (alias inclus) mappées ; les autres
  (`bolt`, `braces`, `lin-rect`, `div-rect`, icônes…) sont dessinées en rectangle avec un
  avertissement.
- Subgraphs imbriqués → conteneurs draw.io (coordonnées relatives), directions par subgraph
  respectées ; subgraph replié (`@{ view: collapsed }`) → nœud simple, ses membres sont omis.
- Liens : flèches point/cercle/croix, doubles, épais, pointillés, courbes (`curved=1` via les
  points de dagre), étiquettes ; liens invisibles omis.
- Styles : `classDef` (dont `default`), `class`, `style`, `linkStyle` → couleurs (hex, `rgb()`,
  noms courants), épaisseur, gras/italique, contour en tirets.
- Non repris à l'origine : positions exactes des étiquettes, `click`, icônes/images, labels
  markdown riches. Repris depuis (voir « Fidélité du rendu » ci-dessous), sauf icônes/images.

Fidélité du rendu (toutes familles Mermaid) : les détails de rendu font partie de la
traduction. Deux sources, croisées :
- Géométrie exacte depuis le layout merman : extrémités des liens épinglées
  (`exitX/exitY/exitDx/exitDy/exitPerimeter=0`, idem `entry*`), points intermédiaires,
  étiquette centrale et étiquettes d'extrémité à leur position (`offset` relatif au milieu du
  tracé), rayon d'angle (`absoluteArcSize`), zone de texte (`spacing*` depuis `labelBounds`),
  relations C4 depuis leurs points de départ/arrivée.
- Apparence depuis le SVG rendu par merman, styles résolus dans `racapetpet-svg` :
  analyse `cssparser`, sélecteurs et spécificité `selectors` (Servo), couleurs
  `cssparser-color` ; seuls la cascade (`!important`, style inline, attributs de
  présentation), l'héritage et `em`/`%` sont propres au projet : couleurs du thème (hex, `rgb[a]`, `hsl[a]`, noms CSS,
  alpha composé sur blanc), épaisseurs, motifs de tirets (motifs Mermaid « dimensionnés au
  tracé » ramenés à leur unité), ombre, opacité, police (famille, taille, couleur, graisse,
  style, alignement), fond d'étiquette, rayon CSS `rx`. Les labels HTML (`foreignObject`)
  deviennent du HTML draw.io (gras, italique, liens, `span style`…), les textes SVG multi-lignes
  aussi ; compartiments de classes et lignes d'attributs ER placés comme dessinés ; cadres de
  séquence (onglet, conditions, séparateurs) et textes C4 ligne par ligne (tailles, graisses).
- Tous les champs sources non mappés restent des propriétés (y compris ceux de présentation).
- Approximations restantes : courbes (draw.io `curved=1` passe par les points, Mermaid trace
  des B-splines « basis ») ; interligne HTML (Mermaid 1.5, draw.io ~1.2) ; colonnes des
  attributs ER fusionnées en une ligne ; couleur de la ligne de vie séquence (draw.io n'a qu'un
  `strokeColor` pour l'en-tête et la ligne).
- Polices : la liste CSS `font-family` complète passe dans l'IR, ainsi que les `@font-face` du
  SVG source (`Diagram::fonts` : famille + `url()` du fichier, `local()` ignoré). Le writer
  draw.io résout chaque liste (`racapetpet_drawio::font`, trait `FontResolver`) : `@font-face`
  du diagramme, puis polices déclarées (`--font FAMILLE=URL`), polices système / génériques de
  draw.io, puis Google Fonts (« X Variable » → X). Le catalogue Google est téléchargé à
  l'exécution, une fois, au premier besoin (`GoogleFonts::online`, feature `web-fonts`) ;
  injoignable → avertissement, rien n'est résolu par Google. draw.io charge la police à
  l'ouverture via `fontSource` (feuille CSS ou fichier de police). La bibliothèque s'en tient par
  défaut aux polices système (`FontChain::system`) ; la CLI ajoute Google sauf `--no-web-fonts`.
  merman ignore `themeCSS`, donc pas encore de `@font-face` depuis une source Mermaid.
- Outils : `cargo run -p racapetpet-mermaid --example svg -- f.mmd [layout]` (SVG ou snapshot
  de référence), `--example coverage -- fixtures/*/*.mmd` (éléments sans apparence reprise),
  `cargo run -p racapetpet-svg --example dump -- f.svg [attribut]`.

### 3.4 PlantUML (`racapetpet-plantuml`)

Fork plantuml-rs : préprocesseur + stdlib (C4 inclus) + parseurs inchangés. Ajout dans le fork
d'une passe d'extraction qui, après le layout `svek` (graphe) ou le layout séquence, expose
entités, liens et positions sans passer par le SVG. Ce crate convertit ensuite vers l'IR.
Si l'extraction s'avère trop intrusive pour un type donné : plan B `puml` pour ce type.

### 3.5 CLI

```
racapetpet convert in.mmd|in.puml [-o out.drawio] [--from mermaid|plantuml]
           [--compress] [--fallback image|error] [--layout source|dagre]
racapetpet check in.*        # parse + conversion à blanc, code retour CI
```

Détection du langage par extension puis par contenu (`@startuml`, mots-clés Mermaid).
Markdown : extraction des blocs ```mermaid / ```plantuml (une page draw.io par bloc) en phase 2.

---

Bilan M3/M4/M5 côté Mermaid (classe, état, ER, séquence, C4) :
- Classe : `swimlane` + `stackLayout`, une ligne par attribut/méthode, séparateur entre
  sections, stéréotype `«…»`, abstrait en italique, statique souligné ; namespaces →
  conteneurs ; relations (héritage, composition, agrégation, dépendance, réalisation,
  lollipop) avec cardinalités aux extrémités ; notes reliées en pointillés.
- État : début/fin, choix, fork/join, états composites (conteneurs), concurrence (`--`),
  notes ; transitions courbes.
- ER : entités en compartiments (`type nom PK/FK/UK "commentaire"`, PK souligné), alias,
  cardinalités `ERmandOne`/`ERzeroToOne`/`ERoneToMany`/`ERzeroToMany`, relations non
  identifiantes en pointillés, sous-graphes.
- Séquence : lifelines (`umlLifeline`, acteur/boundary/control/entity), activations,
  messages (plein/pointillé, croix, ouvert, bidirectionnel, asynchrone), auto-messages,
  `autonumber`, notes, `box`, `rect`, fragments `umlFrame` avec conditions et séparateurs
  de sections.
- C4 : Person/System/Container/Component (+ Db, Queue, `_Ext`), boundaries, `Rel`/`BiRel`/
  `Rel_Back`, technologie entre crochets ; styles de `Sidebar-C4.js`.
- Tous les exemples de la doc Mermaid 12.4.1 passent (classe 38, état 22, ER 25,
  séquence 38, C4 6) ; exemples commités `examples/m3-*.drawio`.
- Non repris : positions fines des étiquettes, `classDef` des états, mise en forme markdown
  riche. Liens `click` et tooltips conservés (attributs `link`/`tooltip` draw.io).

### 3.6 Formes libres et éléments non sémantiques

Cas visés : formes Mermaid sans équivalent (`bolt`, `braces`, `lin-rect`, `icon`, `image`…),
styles arbitraires, et côté PlantUML sprites, `skinparam`, creole, `rectangle`/`card`/`cloud`
libres, `salt`, `ditaa`, diagrammes non pris en charge (gantt, mindmap, pie…).

Trois niveaux, du plus au moins sémantique :

1. **Natif** : forme connue → style draw.io dédié (état actuel).
2. **Libre éditable** : `Shape::Custom { name, drawio: Option<String> }` + `Style::extra`
   (clés/valeurs passées telles quelles). Ordre de résolution :
   a. table forme source → forme draw.io existante (`mxgraph.basic.*`, `mxgraph.flowchart.*`,
      `image`, `cloud`…) ;
   b. sinon **stencil** : le chemin SVG de la forme (pris dans le SVG de merman /
      plantuml-rs, joint par id) converti en stencil draw.io (`shape=stencil(...)`, XML
      compressé) → forme vectorielle exacte, redimensionnable, texte éditable ;
   c. icônes/images/sprites → `shape=image` (data-URI).
3. **Primitives** : pour un diagramme sans mapping sémantique, le SVG complet est découpé en
   primitives draw.io (rect, ellipse, path→stencil, texte, groupes `<g>` → groupes) au lieu
   d'une image unique. Éditable mais sans sémantique. L'image + `mermaidData`/`plantUmlData`
   (M6) reste le dernier recours.

Un module commun `racapetpet-svg` (parse SVG → primitives IR, `usvg`/`roxmltree`) sert aux deux
langages. Chaque repli émet un avertissement nommant l'élément et le niveau utilisé.

### 3.7 Vers Mermaid ↔ PlantUML

Ce que ça impose, à anticiper dès maintenant :

- **Séparer sémantique et géométrie** : `Diagram` = modèle sémantique + `Layout` optionnel
  (bornes, waypoints). Un diagramme sans layout reste valide (sortie texte) ; l'écrivain
  draw.io exige un layout ou en calcule un.
- **Modèles par famille** là où le graphe ne suffit pas, surtout la **séquence** : participants
  ordonnés, messages ordonnés, activations, fragments en arbre (`alt`/`else`/`loop`…). Aujourd'hui
  ces informations ne sont que géométriques (frames, y des messages) : à remonter du sémantique
  de merman, pas du layout.
- **Attributs non portables** conservés dans `extensions: Map<lang, …>` (ex. `skinparam`,
  `classDef`, directives Mermaid) pour un aller-retour sans perte dans un même langage.
- **Émetteurs texte** : `racapetpet-mermaid::emit` et `racapetpet-plantuml::emit` (IR → source),
  avec rapport de pertes (ce qui ne s'exprime pas dans la cible).
- **Lecture draw.io** (plus tard) : mxfile → IR, pour draw.io → Mermaid/PlantUML, au moins
  pour les fichiers produits par racapetpet (ids et styles connus).
- Tests : aller-retour `source → IR → source → IR` égal sur le sémantique ; croisé
  Mermaid → PlantUML → rendu, comparaison d'invariants (nœuds, liens, étiquettes).

## 4. Jalons

| # | Contenu | Critère de sortie |
|---|---|---|
| M0 ✅ | Workspace, CI (fmt, clippy, test), submodules, `racapetpet-ir`, écrivain draw.io minimal (vertex/edge/geometry, compression) | Un `.drawio` écrit à la main en IR s'ouvre dans draw.io (`examples/m0-sample*.drawio`, ouverture à confirmer à la main) |
| M1 ✅ | Mermaid flowchart (formes, subgraphs, styles de liens, `classDef`/`style`) | Les 108 exemples flowchart de la doc Mermaid 12.4.1 convertis, snapshots stables (voir §3.3) |
| M1.5 (✅ sauf séparation layout) | Refonte IR : sémantique/layout séparés, modèle séquence ordonné, `Shape::Custom` + `Style::extra`, formes Mermaid manquantes via table draw.io puis stencils SVG | Plus aucun repli rectangle silencieux sur les 237 exemples Mermaid (vérifié par les tests). Reste : rendre la géométrie optionnelle, à faire avec les émetteurs texte (M7) |
| M2 | Fork plantuml-rs + extraction positionnée ; PlantUML activity + class | Idem sur les fixtures plantuml-rs |
| M3 (Mermaid ✅) | Sequence (les deux langages) : lifelines, messages, activations, fragments, notes | Oracle : mêmes participants/messages que draw.io |
| M4 (Mermaid ✅, + classe) | State, ER (Mermaid), component/usecase (PlantUML) | idem |
| M5 (Mermaid ✅) | C4 (Mermaid `C4Context`… et C4-PlantUML via stdlib) | Shapes C4 natives draw.io |
| M6 | Niveau primitives SVG (`racapetpet-svg`) puis repli image SVG + `mermaidData`/`plantUmlData`, extraction Markdown, binaire release | Tous les types non pris en charge produisent une image ré-éditable |
| M7 | Émetteurs Mermaid et PlantUML (IR → texte), rapport de pertes, aller-retour testé ; lecture draw.io en option | Conversion croisée flowchart/séquence/classe/état |

---

## 5. Tests

- **Fixtures** : exemples de `specs/mermaid` (docs, demos) et fixtures de plantuml-rs.
- **Snapshots** `insta` sur le XML non compressé (IDs déterministes).
- **Validation structurelle** : chaque `source`/`target` existe, parents valides, géométries
  finies, pas de chevauchement grossier (tests de propriétés `proptest` sur l'IR).
- **Oracle draw.io** : script Node (dans `tools/oracle/`) qui charge
  `specs/drawio/.../drawio-{mermaid,plantuml}.min.js` et produit le XML de draw.io pour la même
  entrée ; on compare des invariants (nombre de sommets/liens, étiquettes, types de formes),
  pas le XML brut. Requiert d'autoriser l'exécution de Node dans l'environnement.
- **Rendu visuel** (optionnel) : export PNG via draw.io desktop / `drawio-exporter` pour revue.

---

## 6. Risques

- **APIs instables** (merman 0.x, plantuml-rs 0.x) : versions épinglées, adaptateurs isolés
  dans un crate chacun.
- **Licence EPL-2.0** de `graphviz-pure` (layout PlantUML) : copyleft faible au niveau fichier,
  compatible avec un binaire distribué mais à documenter ; alternative = layout `dugong`.
- **Fidélité de mise en page** : les positions viennent du moteur source ; draw.io pourra
  toujours ré-agencer (`--layout dagre` comme option).
- **Texte** : mesures de police différentes entre moteurs et draw.io → marges de sécurité sur
  les largeurs, `whiteSpace=wrap;html=1`.
- **Séquence et C4** : pas de layout de graphe standard ; dépendance forte à l'extraction
  des positions des moteurs.

## 7. Points encore ouverts

- Licence de racapetpet (MIT/Apache-2.0 proposé, cohérent avec merman).
- Nom/visibilité du fork plantuml-rs et politique de contribution amont.
- Besoin d'un binding WASM (conversion dans le navigateur) : hors MVP.
