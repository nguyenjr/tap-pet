# Tap Pet

A lightweight Windows taskbar companion combining an ambient desktop pet, non-intrusive notifications, a toggleable Idle RPG lane, and privacy-first activity tracking.

## Language

**Overlay**:
The transparent, click-through window anchored along the Windows taskbar that renders the active Pet, Idle RPG lane, and notification cards.
_Avoid_: HUD, widget, pet window

**Pet Pack**:
A sprite and metadata bundle (bundled in the app or loaded from a local directory) that defines a creature's visual appearance and animations.
_Avoid_: Pet folder, sprite pack, asset

**Pet**:
The user's persistent companion and RPG character backed by a Pet Pack, holding its own level, XP, current Wave, combat stats, and equipped gear.
_Avoid_: Character, avatar, companion sprite

**Enemy**:
A transient combatant spawned in an Idle RPG Wave, rendered using an eligible Pet Pack's spritesheet or a Shadow Clone of the active Pet.
_Avoid_: Mob, monster, rival pet

**Shadow Clone**:
A visually tinted, mirrored copy of the active Pet used as a fallback Enemy when no other eligible Pet Packs are available.
_Avoid_: Doppelganger, placeholder enemy

**Equipment**:
A stat-bearing item (Weapon or Charm) earned from Wave loot drops that stacks in inventory and can be assigned to a Pet's equipment slots.
_Avoid_: Gear, artifact, loot item

**Companion Mode**:
The ambient desktop mode where the active Pet idles, patrols, and reacts to notifications along the taskbar without combat.
_Avoid_: Idle mode, normal mode

**Idle RPG Mode**:
The automated combat mode where the active Pet marches along the lane, battles Waves of Enemies, earns XP and gold, and collects Equipment.
_Avoid_: Battle mode, combat mode

**Wave**:
A discrete encounter group of one or more Enemies—or a single Boss every fifth Wave—that the active Pet must clear to advance.
_Avoid_: Stage, level, round

**Built-in Reminder**:
A recurring wellness timer (hydration or break) driven directly by user preferences rather than stored as a Custom Reminder.
_Avoid_: System alert, default reminder

**Custom Reminder**:
A user-authored one-time, interval, or scheduled reminder persisted independently of Built-in Reminders.
_Avoid_: Alarm, timer

**Mirrored Notification**:
A Windows Action Center toast relayed to the Overlay as a compact notification card.
_Avoid_: System toast, OS popup

**Input Bucket**:
A time-windowed aggregate of global keystroke and mouse-click counts, separated by mode, containing no key codes, characters, or cursor coordinates.
_Avoid_: Keylog, activity log, telemetry event

**Theme**:
A built-in visual and audio presentation applied across both the Settings window and the Overlay.
_Avoid_: Skin, style, color scheme

**Theme Variant**:
An optional color palette selectable within a Theme, such as Materia's classic window gradients.
_Avoid_: Preset, sub-theme, swatch
