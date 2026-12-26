# SettleTown — Linear Roadmap ("Large Rock" Projects)

## Overview
To keep Linear focused on shippable milestones rather than fragmented 0-issue ideas, **SettleTown** is organized into **five sequential, phase-based Projects** aligned with the Game Design Document, plus one evergreen **Technical Debt** project.

Only the current active milestone (`Basic Setup`) and `Technical Debt` need active issues; Projects 2–5 can remain in **Planned** or **Backlog** status as clean buckets for future ideas.

---

## Large Rock Projects

### 1. Basic Setup *(Active — Milestone 1)*
**Goal:** Establish the playable technical foundation of SettleTown.
* **Core Systems:** Input/movement pipeline, directional animation, camera follow, 6-layer `WorldLayer` stack with band-scoped Y-sorting, and same-layer AABB collision.
* **Entity Pipeline:** `.entity.json` schema, custom `AssetLoader`, spawner, and Entity Editor.
* **Procedural World Generation:** World size, 2–3 starter biomes, water density, forest density, basic elevation layer (water/flat/hill), and biome-driven static prop spawning.
* **Exploration & Fog of War:** Generic `VisionSource` component (`base_radius`, `faction`) with elevation-modified sight radius and `Unexplored` / `Explored` / `Visible` states.
* **Menus & State Flow:** Main Menu, New Game setup (world params + cosmetic character select), `Esc` Pause Menu, and clean world teardown.
* **Persistence:** Save/load schema and Load Game UI (world tiles, elevation, static entities, player archetype/position, Fog of War grid).

---

### 2. Starting Phase: Founding the Town *(Planned)*
**Goal:** Build the first complete gameplay loop from arrival on the frontier to founding a settlement.
* **Starting Vehicles & Mounts:** Archetype-specific transport (Conestoga wagon with oxen, horse & saddlebags, optional light cart/pack mule) with cargo/mobility trade-offs.
* **Archetype Mechanics:** Starting perks, stats, and gear for starter characters (e.g., BadlandsBart, DoctorDaniel, KillerKate, MarshalMilton, BankerBill, EntrepreneurEllie).
* **Resource & Water Discovery:** Hidden water table, well-digging, foraging/hunting, and basic resource gathering.
* **Early Survival & Time:** Day/night cycle, hunger/stamina, and light survival management.
* **Founding the Town:** Initial shelter construction (with optional wagon dismantling), High Street placement, and Town Naming UI.
* **Inventory & Apparel (Foundational):** Core inventory/toolbelt management and a holistic design pass for the layered **Clothing / Apparel** system.

---

### 3. Midgame: Settlers & Town Management *(Planned)*
**Goal:** Shift from solo frontier survival to community growth, infrastructure, and NPC simulation.
* **NPC Settlers:** Traveler arrivals, occupations (Blacksmith, Doctor, Gambler, Outlaw, Merchant, Preacher), personality traits, and housing/retention logic.
* **Shared Friendly Vision:** Friendly NPCs automatically clear Fog of War around the growing town using the existing `VisionSource` architecture.
* **NPC & Event Scripting:** Scripting framework for settler behaviors, schedules, and dynamic frontier events (gunslingers, tycoons, snake oil salesmen).
* **Relationships & Reputation:** Dynamic NPC-to-player and NPC-to-NPC relationships (alliances, rivalries, partnerships).
* **Town Infrastructure & Economy:** Public buildings (Tavern, Sheriff Station, General Store, Post Office, Bank) and core trade/production loops.

---

### 4. Endgame & The Supernatural Reckoning *(Planned)*
**Goal:** Deliver high-stakes governance, external threats, supernatural climax, and replayability.
* **Governance & Specialization:** Mayor/Sheriff leadership roles, town specialization (ranching, mining, trade, outlaw haven), and regional reputation.
* **External Threats:** Bandits, rival towns, and market crashes.
* **The Supernatural Reckoning:** Omens, missing settlers, failing crops, haunted mine exploration, and player response paths (Investigate, Protect, Escape).
* **Permadeath & Endings:** Permanent death stakes and personalized ending screens.
* **New Game Plus (Legacy System):** Ruins of the old town, inherited reputation, environmental aftermath, family lineage, and heirlooms.

---

### 5. Polish, Atmosphere & Release Prep *(Planned)*
**Goal:** Elevate visual/audio presentation, player-facing settings, and build/release readiness.
* **UI & UX Polish:** Stylized Old West UI art (9-slice panels, parchment map overlay) and **Configuration UI** for player-facing settings.
* **Visual Atmosphere:** Entity shadows and environmental effects (weather, dust storms, dynamic lighting).
* **Audio:** Ambient Western folk soundtrack and frontier/supernatural SFX.
* **Asset & Release Pipeline:** Headless texture-atlas packing (`--pack-assets` in `src/editor.rs`), **Externalize Strings** (localization prep), and Steam packaging.

---

### ∞. Technical Debt *(Evergreen)*
**Goal:** Ongoing architectural health across the entire lifecycle of the game.
* Refactors, unit/integration test coverage, performance profiling, and Bevy engine version upgrades.

---

## Existing Linear Project Triage

| Previous Project | Disposition | Destination / Notes |
| :--- | :--- | :--- |
| **Basic Setup** | **Keep (Active)** | Remains Project 1, organized into 5 sequential Linear Milestones. |
| **Technical Debt** | **Keep (Evergreen)** | Permanent catch-all for refactors and upgrades. |
| **Create a world entity editor** | **Complete & Close** | Move the headless asset-packing issue to **Polish, Atmosphere & Release Prep** (or **Technical Debt**), then mark the project Completed. |
| **Make map exportable** | **Merge & Delete** | Fold its 2 issues into `Basic Setup` → **Milestone 5 (Save / Load & Smoke Test)**, then delete the project. |
| **Clothing** | **Cancel / Shelve** | Close remaining open issues as *Won't Fix / Canceled* and archive the project; revisit holistically in **Starting Phase** once inventory and archetypes exist. |
| **Generic Loading Framework** | **Delete** | Premature abstraction; Bevy's `AssetServer` + custom `AssetLoader`s are sufficient. |
| **Make Scripting of NPCs and Events Possible** | **Delete (Fold Forward)** | Covered under **Midgame: Settlers & Town Management**. |
| **Configuration UI** | **Delete (Fold Forward)** | Covered under **Polish, Atmosphere & Release Prep**. |
| **Make entities cast shadows** | **Delete (Fold Forward)** | Covered under **Polish, Atmosphere & Release Prep**. |
| **Add environmental effects** | **Delete (Fold Forward)** | Covered under **Polish, Atmosphere & Release Prep**. |
| **Externalize Strings** | **Delete (Fold Forward)** | Covered under **Polish, Atmosphere & Release Prep**. |