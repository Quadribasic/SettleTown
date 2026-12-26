# Project: Basic Setup (Milestone 1)

## Objective
Establish the playable technical foundation of **SettleTown**: menu flow, procedural world generation, entity authoring, save/load persistence, layered movement/collision, and a Fog of War exploration system.

By the end of this project, a player can configure and generate a new world, select a character, explore and reveal the map, save their progress, return to the title screen, and reload that exact world state.

---

## In Scope

### 1. Menu System & State Flow
* **Main Menu:** Functional placeholder `bevy_ui` screen with **New Game**, **Load Game**, and **Quit**.
* **New Game Setup:** UI to configure world generation parameters and select a starting character.
* **Pause Menu (`Esc`):** Supports **Resume**, **Save**, **Return to Main Menu**, and **Quit**, with clean world entity and resource teardown when exiting to the menu.

### 2. Entity Editor
* Standalone/integrated tooling for authoring `.entity.json` definitions, including visual render bounds, collision bounding box manipulation, and Y-sort offsets.

### 3. Character Selection
* Selectable from a finite list of starter archetypes (e.g., BadlandsBart, DoctorDaniel).
* Scoped to **identity and sprite selection only** (spawns the chosen spritesheet and persists the archetype ID; stats, perks, and starting gear are deferred).

### 4. Procedural World Generation
* Generates a tilemap and spawns static `.entity.json` world props (trees, boulders) based on the following parameters:
  1. **Size of world**
  2. **Number of biomes** (2–3 starter biomes)
  3. **Density of water**
  4. **Forest density**
* Includes a basic **elevation layer** (e.g., water, flat ground, hills) to support terrain-affected visibility.

### 5. Save / Load & World Persistence
* Serializes and restores the minimum playable world state to/from disk:
  * World tiles and elevation data
  * Spawned static entity IDs and positions
  * Selected player archetype and coordinates
  * Fog of War discovery grid

### 6. Exploration & Fog of War
* **Discoverable Map:** The world begins completely blacked out (unexplored) and reveals dynamically as the player moves.
* **Three Visibility States:**
  * *Unexplored:* Completely blacked out.
  * *Explored (Fog of War):* Dimmed/desaturated terrain and static landmarks visible.
  * *Actively Visible:* Full brightness within the active sight radius.
* **Generic Vision Architecture:** Implemented via a reusable `VisionSource` component (`base_radius`, `faction`) with **variable sight radius** (e.g., expanded when standing on hills). Only the player character acts as a vision source in this milestone, preparing for shared friendly NPC vision in later phases.

### 7. Player Movement & World Layering
* Directional player movement, idle/walk/run sprite animation, camera follow, and same-layer solid collision across the 6-layer `WorldLayer` stack with band-scoped Y-sorting.

---

## Out of Scope (Deferred to Milestone 2+ / Starting Phase)
* **Gameplay Actions:** Digging wells, combat, foraging/hunting, inventory, and survival mechanics.
* **Starting Vehicles & Mounts:** Conestoga wagons, horses/saddlebags, and pack carts.
* **Town Building & Progression:** No building placement, no NPCs, and no transitions into later game phases (`StartingPhase` / `Midgame`).
* **World Editor & Extra Gen Layers:** No interactive manual tile/map placement editor; arable land density and hidden water table layers are deferred.
* **Polish & Meta Systems:** Stylized Old West UI art, configuration/settings UI, shadows, environmental effects, and string externalization.

---

## Linear Project Milestones

Issues within `Basic Setup` are organized into **5 sequential milestones**, ordered by technical dependency so each ends in a runnable, testable checkpoint:

| # | Linear Milestone | Included Work | Testable Checkpoint |
| :--- | :--- | :--- | :--- |
| **1** | **Core Foundation & Entity Pipeline** | Existing foundational issues: input/movement pipeline, directional animation, camera follow, 6-layer `WorldLayer` + Y-sorting, `.entity.json` schema/loader/spawner, AABB collision, and Entity Editor wrap-up. | Player walks/runs smoothly around authored `.entity.json` props with proper Y-sorting and same-layer collision. |
| **2** | **Procedural World Generation** | `WorldGenParams` struct (size, 2–3 biomes, water density, forest density), tilemap + basic elevation layer (water/flat/hill), and biome-driven spawning of static `.entity.json` props. | Booting into the world generates a varied map with hills, water, and colliding trees/boulders from a seed/config. |
| **3** | **Exploration & Fog of War** | Generic `VisionSource` component (`base_radius`, `faction`), elevation-modified sight radius, per-tile visibility grid (`Unexplored` / `Explored` / `Visible`), and Fog of War rendering overlay. | World starts blacked out; walking around reveals terrain, dims previously explored areas, and expands sight range on hills. |
| **4** | **Menus, Character Select & State Flow** | Starter archetype registry (sprite + ID), Main Menu (`New Game` / `Load Game` / `Quit`), New Game setup screen (world gen params + character picker), `Esc` Pause Menu, and clean world teardown (replacing `KeyQ` hard exit). | Full loop from Main Menu -> configure world & pick character -> play -> Pause -> return to Main Menu with zero leaked entities. |
| **5** | **Save / Load & Smoke Test** | Save-game schema (tiles, elevation, static entities, player archetype/position, Fog of War grid), serialize/deserialize to disk (folding in map export issues), Load Game UI, and final end-to-end smoke test. | Save a partially explored world, quit to Main Menu, reload it, and verify the exact world, player, and Fog of War state return. |

---

## Definition of Done (Smoke Test)
1. Launch the game to the **Main Menu**.
2. Start a **New Game**, adjust world generation parameters, and pick a character archetype.
3. Spawn into the generated world, walk/run around colliding with generated trees/obstacles, and verify **Fog of War** clears dynamically (with sight radius responding to elevation).
4. Open the **Pause Menu**, **Save** the game, and **Return to Main Menu** with clean state teardown.
5. **Load** the saved game and verify the exact world layout, static entities, player archetype/position, and explored Fog of War state are restored.