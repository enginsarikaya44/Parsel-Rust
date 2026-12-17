---
name: parsel-desktop
description: Use when the user asks to organize, tidy, group or restyle their Windows desktop, desktop icons or Parsel fences. Controls the Parsel desktop organizer through parsel-cli.
---

# Parsel desktop organizer

Parsel (Rust edition, same CLI) shows the Windows desktop's items inside glass panels called **fences**. A fence can hold several **tabs**.
One tab is the **desktop fence** (`desktop_fence: true`): items that match no rule land there.
Files are never moved or deleted by these commands; only where they are *shown* changes.
A tab with a `folder` is a **folder portal**: it shows that folder's live contents (create with `fence.create name=… folder=<path>`); its items cannot be changed with `item.move`.

## Always start with

```
parsel-cli describe
```

It returns every command, every setting key with its allowed values, the current fences with their items, and the sorting rules. Output is JSON.

## Workflow

1. `parsel-cli describe` — read the current layout.
2. `parsel-cli snapshot.save name="before AI"` — so the user can undo from Settings → Layout and backups.
3. Make changes, e.g.
   - `parsel-cli fence.create name="Docs" x=320 y=40 w=320 h=260`
   - `parsel-cli rules.add field=ext value=".pdf,.docx" to="Docs"` then `parsel-cli rules.apply`
   - `parsel-cli item.move item="report.pdf" to="Docs"`
   - `parsel-cli fence.set fence="Docs" key=icon_size value=large`
   - `parsel-cli fence.set fence="Docs" key=tint value="#F7630C"`
   - `parsel-cli fence.merge fence="Folders" into="Programs"` (two fences become one fence with tabs)
   - `parsel-cli set key=theme value=glass`
4. `parsel-cli list` — verify, then tell the user what changed and that the snapshot can restore the old layout.

Arguments are `key=value`; values may be JSON (`items='["a.pdf","b.pdf"]'`). Fences, tabs and items can be referenced by id or by name.
If Parsel is running, changes appear instantly (`"via": "app"`); otherwise they are written to the config file and applied on next launch.
