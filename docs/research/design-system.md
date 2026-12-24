# Design system sources

> A dated note, gathered 2026-11-30: its file paths, and what it says is built or not, are from that time.

Research notes, gathered 2026-11-30. Scope: what four platform design systems, the W3C, and six
calendar and planner apps say about spacing, type, colour, shape, elevation, motion, controls and
writing, and what katlendar takes from each. The rules themselves are in `docs/design.md`.

Citation conventions used below:

- A bare link after a claim is the **primary source** and was read for this note.
- **(unverified)** means the claim comes from a search snippet only.

---

## 1. TL;DR

- **Spacing:** everyone uses a 4 px base. Fluent adds 2, 6 and 10 so icons sit on the grid.
  **katlendar's take:** a ramp of 2, 4, 6, 8, 12, 16, 24 and 32, and nothing between.
- **Type:** macOS has a 13 pt body text and a 10 pt minimum, and its titles are 15, 17, 22 and 26.
  **katlendar's take:** six sizes instead of today's ten, with 14 and 15 px for body and UI text
  because egui's font renders smaller than SF.
- **Shape:** Fluent's radii are 2, 4, 8 and 12, and M3's are 4, 8, 12, 16, 28 and full. Both say
  a nested radius is the outer one minus the padding. **katlendar's take:** 4, 6, 8 and 12, plus
  full; keep the squircle.
- **Colour:** use roles, not values: surface, on-surface, a muted variant, primary, error. Pair each
  fill with its "on" colour. Text needs 4.5:1, and a control's edge or a state needs 3:1.
- **Buttons:** at most one prominent button per view. Show the preferred choice by style, not size.
  Never make a destructive action primary. Add an ellipsis when more input follows.
- **Motion:** 100–250 ms with standard easing for small UI. Fade between top-level views. Offer a
  no-motion setting.
- **Writing:** short, neutral, verb-first buttons, no "we", and errors that say how to fix them.
  Sentence case is the better choice for a translated app.
- **Calendar apps:** all six put tasks and events in one view and lean on quick typed entry and
  keyboard commands. The look they share is calm, with tinted blocks and little chrome.

## 2. Spacing and grid

https://fluent2.microsoft.design/layout

- The base unit is 4 px. Fluent's global ramp is `size20` 2, `size40` 4, `size60` 6, `size80` 8,
  `size100` 10, `size120` 12, `size160` 16, `size200` 20, `size240` 24, `size280` 28, `size320` 32,
  `size360` 36, `size400` 40, `size480` 48, `size520` 52 and `size560` 56.
- The 2, 6 and 10 steps exist to pad icons onto the 4 px grid. Space is measured from bounding
  boxes.
- Space groups things better than dividers: "creates logical sections … without having to use
  lines".
- "Use spacers as a tool for creating consistency, rather than blindly." In lists, left-align the
  text and centre the icons.
- Fluent's touch targets are 44×44 on iOS and the web, and 48×48 on Android.

https://developer.gnome.org/hig/patterns/containers/boxed-lists.html

- Settings live in boxed lists. A row has one control, two at most. Clicking the row background
  works the row's control.
- Tell a row's texts apart by size, weight and colour. Icons in rows are symbolic (monochrome line).
- An editable list has an add button at the top or an add row at the end, and a remove button at
  the end of each row.

## 3. Type

https://developer.apple.com/design/human-interface-guidelines/typography

- On macOS, the default text size is 13 pt and the minimum is 10 pt.
- The macOS styles, in size/line height:

  | Style | Size / line height |
  |---|---|
  | Large Title | 26/32 |
  | Title 1 | 22/26 |
  | Title 2 | 17/22 |
  | Title 3 | 15/20 |
  | Headline | 13/16 bold |
  | Body | 13/16 |
  | Callout | 12/15 |
  | Subheadline | 11/14 |
  | Footnote and Caption | 10/13 |

- "Minimize the number of typefaces." Show hierarchy with weight, size and colour, and avoid light
  weights at small sizes.

**katlendar's take:** the app's sans renders smaller than SF at the same number. So body text is
14 px and UI text 15, and the ramp is 11, 12, 13, 14, 15 and 17. That replaces today's ten sizes
(10, 11, 11.5, 12, 13, 14, 15, 16, 17 and 18) with the least visible change.

## 4. Shape, stroke and elevation

https://fluent2.microsoft.design/shapes

- The four forms are rectangle, circle, pill and beak.
- The radius tokens:

  | Token | Radius | Used for |
  |---|---|---|
  | None | 0 | |
  | Small | 2 | badges |
  | Medium | 4 | buttons and dropdowns |
  | Large | 8 | large buttons |
  | X-Large | 12 | popovers and sheets |
  | Circle | 50% | |

- Under 32 px, the radius drops to 2. Corners at the window's edge are not rounded.
- Strokes come in four widths: Thin 1, Thick 2, Thicker 3 and Thickest 4 (web).

https://m3.material.io/styles/shape/corner-radius-scale

- M3 has ten steps: none 0, extra small 4, small 8, medium 12, large 16, large increased 20,
  extra large 28, extra large increased 32, extra extra large 48, and full.
- Nest radii with "outer radius − padding = inner radius". Avoid large radii on dense components.

https://fluent2.microsoft.design/elevation

- A shadow combines a key shadow (sharp, for the edge) and an ambient shadow (soft, for the
  distance). The ramp is 2, 4, 8, 16, 28 and 64, where the number is the blur.
- Fluent's uses:

  | Shadow | Used for |
  |---|---|
  | 2 | buttons |
  | 4 | cards |
  | 8 | menus, dropdowns and tooltips |
  | 16 | callouts and hover cards |
  | 28 | sheets and side panels |
  | 64 | dialogs |

- Dark mode doubles the key shadow's opacity, from 14% to 28%. On Windows a stroke takes the place
  of the key shadow.

**katlendar's take:**

- The radii are 4 (chips and badges), 6 (controls), 8 (blocks and cards), 12 (popups and windows),
  and full for pills and dots.
- Strokes are 1 for borders and 2 for focus and the now line.
- There are three shadows:
  - none, for flat content
  - menu, for menus, combos and tooltips
  - window, for dialogs

## 5. Colour

https://m3.material.io/styles/color/roles

- Roles are "paint by number". A surface pairs with on-surface and with on-surface-variant for
  lower emphasis.
- Primary, secondary and tertiary are accents. Error is static and still adapts to light and dark.
- A container colour is a fill, never text. Every "on" colour is for text or icons on its pair.
  The roles guarantee 3:1.
- The surface has five container levels, lowest to highest, for nested areas.

https://developer.apple.com/design/human-interface-guidelines/dark-mode

- Dark colours are not inversions: backgrounds get dimmer and foregrounds brighter. Avoid
  hard-coded colours that don't adapt.
- The minimum contrast is 4.5:1, and Apple aims for 7:1 for small custom text. Soften white
  backgrounds in images.

https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html

- The parts needed to see a control or its state need 3:1 against the colours next to them.
  Inactive controls are exempt.

## 6. Controls

https://developer.apple.com/design/human-interface-guidelines/buttons

- Hit regions are at least 44×44 pt. Every custom button has a press state.
- Show the most likely action with a prominent style, and use one or two prominent buttons per
  view at most. Use style, not size, to mark the preferred choice.
- The roles are normal, primary (accent, answers Return), cancel, and destructive (red).
- Never give the primary role to a destructive button.
- On macOS, a push button that opens another window or view gets a trailing ellipsis. Hovering a
  button shows a tooltip.

https://developer.gnome.org/hig/patterns/controls/buttons.html

- A button carries an icon or a label, not both (header bars excepted). Use one or two button
  widths per window, and give neighbouring buttons the same width.
- Make an invalid button insensitive instead of showing an error afterwards.
- A view gets one suggested or destructive button, never more.

https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html

- A target is at least 24×24 CSS px, or has a 24 px circle of space around it.

**katlendar's take:** controls are 28 px tall and compact buttons 24 px. There are three button
styles: primary (accent fill), secondary (neutral fill) and ghost (no fill until hovered), plus
danger as a role of secondary or ghost. Each window gets one primary button.

## 7. Motion

https://m3.material.io/styles/motion/easing-and-duration/tokens-specs

- The short durations are 50, 100, 150 and 200 ms, the medium ones 250–400, and the long ones
  450–600.
- Selection controls take 200 ms with standard easing.
- Standard easing is `cubic-bezier(0.2, 0, 0, 1)`, standard decelerate `(0, 0, 0, 1)`, standard
  accelerate `(0.3, 0, 1, 1)` and emphasized decelerate `(0.05, 0.7, 0.1, 1)`. M3 Expressive is
  moving to springs.

https://fluent2.microsoft.design/motion

- Motion should be functional, natural, consistent and appealing. Larger elements take longer.
- Switch top-level views with a quick fade, not a slide. Stagger lists with short offsets.
- Offer a "no motion" setting.

**katlendar's take:** the durations are 100 ms for hover and press, 150 ms for opening a popup and
250 ms for moving a view or rail. Use one ease-out curve, and drop all of it when reduced motion is
on.

## 8. Writing

https://developer.apple.com/design/human-interface-guidelines/writing

- Be clear, use fewer words, and write for everyone and for translation.
- Buttons start with a verb: "Send" beats "Let's do it!".
- Pick a capitalisation per element type and keep to it.
- Use possessives sparingly ("Favorites", not "Your Favorites"). Never use "we".
- Errors say what to do and don't say "oops". Empty states give the next step.

https://developer.gnome.org/hig/guidelines/writing-style.html

- Text is short, neutral and translatable. Don't build a sentence across controls. Don't use
  "e.g." or "i.e.".
- GNOME's capitalisation is header case for headings, buttons, menus and tooltips, and sentence
  case for check boxes, fields and body text.
- An ellipsis means more input follows ("Delete…"), and "Preferences" doesn't get one.
- No full stop at the end of headings or single-sentence descriptions.

**katlendar's take:** the app ships in several languages, and header case has no meaning in most
of them. So everything uses sentence case. "…" is the single character. The ellipsis rule follows
GNOME and Apple. Descriptions have no closing full stop unless they run to two sentences.

## 9. Design tokens

https://www.designtokens.org/tr/drafts/format/ (the Design Tokens Community Group's format, a draft
and not a W3C standard)

- A token is a name and a value with a `$type`: color, dimension, fontFamily, fontWeight, duration,
  cubicBezier, number, or a composite such as stroke style or shadow.
- Groups nest. An alias references another token with `{group.token}`.

https://fluent2.microsoft.design/design-tokens

- There are two layers. Global tokens are "context-agnostic and store raw values". Alias tokens add
  meaning and are named so their function is "immediately recognizable".

**katlendar's take:** two layers in `theme.rs`. The raw ramps are `space::S8` and `radius::R8`, and
the role names are `space::ROW_GAP` and `radius::CONTROL`. App code uses only the role names.

## 10. Calendar and planner apps

The vendors' own pages describe features rather than visual rules, so what follows are lessons, not
looks.

- **Things** (https://culturedcode.com/things/features/): a to-do "transforms into a clear white
  piece of paper". Details stay "tucked away in the corner until you need them". Calendar events
  sit at the top of Today with the to-dos below. **Lesson:** progressive disclosure in editors, so
  empty optional fields fold away.
- **Fantastical** (https://flexibits.com/fantastical): natural-language entry is the headline
  feature, and reviewers praise the clean layout. **Lesson:** quick-add is the front door, so give
  it the most polish.
- **Notion Calendar** (https://www.notion.com/product/calendar): "Modern design" means a command
  menu and shortcuts, and project deadlines sit beside events. **Lesson:** keyboard first, and one
  visual language for events and dated tasks.
- **Sunsama** (https://www.sunsama.com/features/timeboxing): "Task Projections" preview how tasks
  fill the day. A task locked to a slot stays put while the rest flow around it. **Lesson:** tell
  planned, locked and done blocks apart at a glance.
- **Akiflow** (https://akiflow.com/features/time-blocking): tasks and meetings share one daily view
  so you can see "whether the plan actually fits". **Lesson:** blocks and events share the grid,
  but a task block must read as a task.
- **Amie** (https://amie.so): the site now sells an AI note taker, and the calendar is no longer
  its focus. Nothing was taken from it.
