# Sarvam Desktop design system

Layout and components follow Claude Desktop (sidebar, centered composer, settings
dialog with a left nav). Colors are Sarvam's own. Tokens live in
`src/index.css` (the tokens themselves come from `sarvam-studio/tokens.css`); components in `src/components/ui/`.

## Color (OKLCH, dark and light)

Warm near-neutral grounds (hue 85, chroma at most 0.01) and one accent.

| Token | Role |
| --- | --- |
| `bg` / `sidebar` / `modal` | Main pane / sidebar and settings nav / dialogs and popovers |
| `surface` / `raised` | Composer, cards, user bubble / hover, selected rows |
| `line` / `line-strong` | Hairlines / hover and focus borders |
| `fg` / `muted` / `faint` | Text / secondary text / help text and captions |
| `accent` (Sarvam blue, hue 256) | Primary actions, selection, focus, links only |
| `success` / `warning` / `danger` (+ `-soft`) | Status badges, approval prompt, errors |

Theme is set by `data-theme` on `<html>`, following the OS when set to System.

## Type

System UI stack (Segoe UI Variable on Windows). Scale: 12 / 13 / 14 / 15 / 16 / 20 / 24 / 30.
Reply text uses `--chat-font` (sans or serif, from Settings) at `--chat-size`
(15 / 16 / 17px) with a line height of 1.7. Code uses Cascadia Code.

## Shape and spacing

4px grid. Control height 32px (28px small). Radius 6 for chips, 8 for controls,
12 for cards and popovers, 16 for the composer and dialogs.

## Components

Button (primary, secondary, ghost, danger), IconButton, Toggle, Select, Segmented,
Row (label and help on the left, control on the right), Section, Badge, Avatar, Empty.
Icons come from lucide-react only. Motion is 150 to 200ms, for state changes only.
