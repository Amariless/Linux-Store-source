---
name: Linux Store
description: Una tienda de apps para Linux, segura y tranquila, que se viste con la paleta del sistema.
colors:
  primary: "#7fbbb3"
  on-primary: "#2d353b"
  primary-container: "#475258"
  secondary: "#83c092"
  secondary-container: "#475258"
  on-secondary-container: "#a7c080"
  tertiary: "#a7c080"
  error: "#e67e80"
  error-container: "#4c3743"
  on-error-container: "#e67e80"
  background: "#2d353b"
  surface: "#343f44"
  surface-container-lowest: "#1e2326"
  surface-container-low: "#3b474e"
  surface-container: "#3d484d"
  surface-container-high: "#475258"
  surface-container-highest: "#4c5258"
  on-surface: "#d3c6aa"
  on-surface-variant: "#9da9a0"
  outline: "#859289"
  outline-variant: "#475258"
typography:
  page-title:
    fontFamily: "Rubik, Inter, Noto Sans, system-ui, sans-serif"
    fontSize: "28px"
    fontWeight: 600
    letterSpacing: "-0.01em"
  section-title:
    fontFamily: "Rubik, Inter, Noto Sans, system-ui, sans-serif"
    fontSize: "18px"
    fontWeight: 600
  title:
    fontFamily: "Rubik, Inter, Noto Sans, system-ui, sans-serif"
    fontSize: "15px"
    fontWeight: 600
  body:
    fontFamily: "Rubik, Inter, Noto Sans, system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 400
    lineHeight: 1.5
  body-small:
    fontFamily: "Rubik, Inter, Noto Sans, system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
  label:
    fontFamily: "Rubik, Inter, Noto Sans, system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 500
  badge:
    fontFamily: "Rubik, Inter, Noto Sans, system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: 600
    letterSpacing: "0.02em"
  mono:
    fontFamily: "ui-monospace, JetBrains Mono, monospace"
    fontSize: "12px"
rounded:
  badge: "6px"
  s: "10px"
  m: "16px"
  l: "24px"
  dialog: "28px"
  pill: "999px"
spacing:
  xs: "4px"
  s: "8px"
  m: "14px"
  l: "24px"
  page-x: "32px"
components:
  button-filled:
    backgroundColor: "{colors.primary}"
    textColor: "{colors.on-primary}"
    rounded: "{rounded.pill}"
    height: "40px"
    padding: "0 20px"
  button-tonal:
    backgroundColor: "{colors.secondary-container}"
    textColor: "{colors.on-secondary-container}"
    rounded: "{rounded.pill}"
    height: "40px"
    padding: "0 20px"
  button-text:
    textColor: "{colors.primary}"
    rounded: "{rounded.pill}"
    height: "40px"
    padding: "0 12px"
  button-danger:
    backgroundColor: "{colors.error-container}"
    textColor: "{colors.on-error-container}"
    rounded: "{rounded.pill}"
    height: "40px"
  chip:
    textColor: "{colors.on-surface-variant}"
    rounded: "{rounded.s}"
    height: "32px"
    padding: "0 14px"
  badge:
    backgroundColor: "{colors.surface-container-highest}"
    textColor: "{colors.on-surface-variant}"
    typography: "{typography.badge}"
    rounded: "{rounded.badge}"
    height: "20px"
    padding: "0 8px"
  app-card:
    backgroundColor: "{colors.surface-container-low}"
    rounded: "{rounded.m}"
    height: "122px"
    padding: "0 14px"
  dialog:
    backgroundColor: "{colors.surface-container-high}"
    rounded: "{rounded.dialog}"
    padding: "24px"
---

# Design System: Linux Store

## Overview

**Creative North Star: "El mostrador de confianza"**

Linux Store is a calm, orderly counter where every app comes with a label showing where it was made. The interface is warm and clear rather than loud: it does not sell, it shows. Each app is presented with what it is, where it comes from and how it is verified, and the user decides without pressure. Technical detail (fingerprints, repositories, commands) lives on the counter in plain sight, but in a quiet second voice: small, monospaced or muted, never shouting over the app itself.

The store wears the user's system rather than its own costume. Colors arrive live from the Caelestia Material 3 scheme (`~/.local/state/caelestia/scheme.json`), light or dark mode follows the system, and the title bar puts its buttons in the same order as KWin or GNOME. The values in this file are the fallback palette (Everforest medium dark). The real palette is whatever the user's desktop says, so every rule here must hold for palettes the store does not control.

Rejected outright:
- **Commercial store:** shouting banners, offers, everything screaming "download me".
- **Admin panel:** grey tables and the density of a system tool (Synaptic, Pamac).
- **Generic SaaS web:** gradients, glassmorphism, identical cards with icons in circles.
- **Anything foreign to the system:** colors or shapes of its own that clash with the desktop.

**Key Characteristics:**
- Palette is borrowed live from the desktop; the store never hard-codes brand colors.
- Layers separate by surface tone *and* soft relief: cards sit slightly lifted, and dialogs float.
- Rounded, friendly geometry: pill buttons, 16px cards, 28px dialogs.
- Facts first: origin, signature and size are always one glance away, in a quieter voice.
- Motion is short and purposeful (140 to 260ms, Material emphasized easing) and respects reduced motion.

## Colors

A borrowed Material 3 palette: muted, desaturated tones from the user's scheme, with one accent (primary) doing almost all the signalling.

### Primary
- **Sello verde-agua** (#7fbbb3, live `--primary`): the accent for filled buttons, active tab, links and text buttons, focus rings, the "installed" check and the Flathub badge. It is the only color that asks for action.

### Secondary
- **Musgo** (#83c092, live `--secondary`): "OK/verified" badges. **Container musgo** (#475258 / #a7c080) for tonal buttons.

### Tertiary
- **Liquen** (#a7c080, live `--tertiary`): native repository badges (pacman, APT, DNF), so the native source and Flathub are always told apart by hue.

### Error
- **Arcilla** (#e67e80 on #4c3743): destructive buttons (uninstall, delete) and blocked-install messages.

### Neutral
- **Carbón profundo** (#1e2326, `--surface-container-lowest`): title bar.
- **Pizarra** (#2d353b to #4c5258, `--background` through `--surface-container-highest`): the tonal ladder that separates page, cards, panels and dialogs.
- **Papel viejo** (#d3c6aa, `--on-surface`): primary text.
- **Salvia** (#9da9a0, `--on-surface-variant`): secondary text, metadata, inactive icons.

### Named Rules
**The Borrowed Palette Rule.** Component styles never introduce new hues. Every color is a palette token or a `color-mix()` of tokens. The only exceptions are scrims and shadows (black with alpha) and the KDE close-button hover red, which mirrors Breeze.

**The Legible-Whatever-the-Palette Rule.** Because the palette is live, `theme.ts` enforces contrast after loading it: text tokens (`on-surface-variant`, `primary`, `secondary`, `tertiary`, the `on-*-container` pairs and `on-selected`) are nudged until they reach WCAG AA 4.5:1 against the surfaces they sit on. Never pick a text/background pair that relies on the scheme happening to be readable.

**The Selected Mix Rule.** Selected chips, tabs and segments use `--selected` / `--on-selected` (primary mixed into the surface), because some schemes give containers and surfaces the same tone.

## Typography

**Body font:** Rubik (fallbacks Inter, Noto Sans, system-ui). It is rounded and friendly but disciplined, and matches the soft geometry.
**Mono font:** the system monospace, used only for fingerprints, URLs, hashes and commands.

The scale is compact, built for a desktop app at 14px base. Hierarchy comes from weight (500/600) and color (on-surface vs on-surface-variant) more than from size jumps.

### Hierarchy
- **Page title** (600, 28px, -0.01em): one per page ("Explorar", "Instaladas").
- **Detail hero name** (600, 40px): the app name on its detail page, the only display-size text.
- **Section title** (600, 18px): shelves and page sections ("Populares", "Tus apps").
- **Title** (600, 15px): app names on cards and rows.
- **Body** (400, 14px, 1.5): descriptions and dialog copy.
- **Body small** (400, 13px): card summaries, chips, buttons in small size, secondary rows.
- **Label** (500, 12px): field labels, uppercase only in the install dialog's fact tiles.
- **Badge** (600, 11px, +0.02em): source badges. This is the smallest size allowed.

## Layout

- **Page:** absolutely positioned and scrolls on its own. Padding is 24px at the top and 120px at the bottom, and the sides are at least 32px. On wide windows the content centers at 1760px max (`max(32px, calc((100% - 1760px) / 2))`), so the scrollbar stays at the window edge.
- **Grids:** `repeat(auto-fill, minmax(260px, 1fr))` with a 14px gap for app cards.
- **Cards:** fixed heights (122px) so rows line up and lists never jump.
- **Spacing rhythm:** 4/8/14/24px, with 28px above section titles.
- **Title bar:** a fixed 48px bar holding brand, segmented tabs in the center and search on the right.
- **Minimum window:** about 900px wide.

## Elevation & Depth

Layers are told apart by surface tone first and soft relief second (confirmed direction: **con relieve**). Resting cards carry a faint ambient shadow so they read as objects on the counter. Hover lifts them a little more. Dialogs and floating panels get the deepest shadow.

### Shadow Vocabulary
- **Card rest** (`--shadow-card`: `0 1px 2px rgb(0 0 0 / 0.16), 0 3px 10px -4px rgb(0 0 0 / 0.22)`): app cards, featured panels, review cards, installed rows.
- **Card lifted** (`--shadow-lift`: `0 10px 24px -12px rgb(0 0 0 / 0.5)`): hovered app card, together with a 3px rise.
- **Floating** (`0 14px 32px -12px rgb(0 0 0 / 0.55)`): jobs panel, update toast.
- **Dialog** (`0 24px 60px -12px rgb(0 0 0 / 0.55)`): modals, over a `rgb(0 0 0 / 0.45)` scrim.
- **Primary glow** (`0 2px 10px color-mix(primary 35%)`): filled button hover only.

In light mode the same shadows are used at roughly half strength, because they are black with alpha.

**The Quiet Relief Rule.** Relief is ambient, never dramatic. No colored shadows except the primary glow on a filled button. No inner shadows, and no glass or blur behind surfaces.

## Shapes

Generous, friendly rounding with a clear ladder:
- 6px: badges.
- 10px: chips, small surfaces.
- 14px: inner tiles.
- 16px: cards.
- 24px: large panels and hero.
- 28px: dialogs.
- Pill (999px): every button and the search field.
- Circles: icon buttons, the "installed" check and dots.

Borders are rare: 1px `outline-variant` on chips and outlined buttons only.

## Components

### Buttons
Friendly pills that state one action each.
- **Shape:** pill, 40px tall (32px small) with 20px side padding, weight 500.
- **Variants:** filled (primary), tonal (secondary container), outlined (outline-variant border, primary text), text (primary text), danger (error container).
- **States:**
  - Hover is an 8% currentColor overlay, shown only while the pointer is inside the window (`html.pi`), and the filled variant adds the primary glow.
  - Active scales to 0.97.
  - Disabled is 45% opacity.
  - Focus shows a 2px primary outline offset by 2px.

### Icon buttons
40px circles (30px in the jobs panel, 24px minimum) that use on-surface-variant and go to on-surface with a 9% overlay on hover. They always carry an `aria-label`.

### Chips
Filter toggles: 32px tall, 10px radius, 1px outline-variant border. The selected state uses `--selected` / `--on-selected` with no border and exposes `aria-pressed`.

### Source badges
Small 20px tags that say where an app comes from. Flathub uses primary, native repos use tertiary and verified uses secondary, each at about 20% tint behind full-strength text.

### App card (signature)
The counter's product label.
- **Layout:** a 122px tall row with the icon on the left (with an "installed" check overlay), then name, summary (two lines max), source badges and rating.
- **Surface:** surface-container-low with the card-rest shadow.
- **Hover:** lifts 3px to the card-lifted shadow while the icon tilts and scales slightly.
- **Motion:** entry is a staggered fade-and-rise (420ms, 22ms per card).

### Install dialog (signature)
The trust moment.
- **Header:** app icon and name, with "Revisa el origen y la firma antes de continuar."
- **Body:** a grid of fact tiles (origin, version, signature with fingerprint in mono, download and disk size, permissions), then a collapsible "Comando que se ejecutará" and a polkit note.
- **Footer:** Cancelar (text) and Instalar (filled).

### Title bar
A custom bar.
- **Window buttons:** follow KWin/GNOME order and style.
- **Tabs:** a segmented control with a sliding indicator, and the active tab exposes `aria-current="page"`.
- **Search:** a pill search field; Ctrl+F or "/" focuses it.

### Dialogs
- **Container:** surface-container-high with a 28px radius and 24px padding over a 45% scrim. Height animates with the content.
- **Behavior:** focus moves into the dialog on open, Tab stays inside it, Esc or a backdrop click closes it, and focus returns to the opener.

## Do's and Don'ts

### Do:
- **Do** take every color from palette tokens or `color-mix()` of them, so a scheme change in Caelestia restyles the whole store live.
- **Do** show origin, version, signature and size before any action that changes the system, with technical values in mono and muted color.
- **Do** keep cards at fixed heights (122px app cards) so grids never jump while loading.
- **Do** give resting cards `--shadow-card` and hovered cards `--shadow-lift`, as the confirmed direction is soft relief.
- **Do** label every icon-only control with `aria-label`, and mark selection with `aria-pressed` or `aria-current`.
- **Do** keep motion between 140 and 420ms with `--ease` / `--ease-emph`, and make every infinite animation stop under `prefers-reduced-motion`.

### Don't:
- **Don't** add banners, offers, countdowns or "download now" pressure: no commercial-store look.
- **Don't** fall back to grey data tables or admin-panel density for app lists.
- **Don't** use gradients, glassmorphism, blur or icon-in-a-circle feature cards.
- **Don't** hard-code hues in components: no brand colors of the store's own that clash with the desktop.
- **Don't** pair text and background tokens that only pass contrast with the fallback palette; the user's scheme can be anything.
- **Don't** go below 11px text (badges) or below 24px interactive targets.
