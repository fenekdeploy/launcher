# A room's FTB Quests book

The host's launcher sends its room's FTB Quests book to the worlds service
(`PUT /v1/sessions/{session}/quests/book`) so that members see it while the world is closed
and on computers without the book. The body is one JSON object, at most 2 MiB, in the words
of the host's language. The service refuses a book that is not exactly as below; it does not
repair one.

```json
{
  "version": 1,
  "shape": "circle",
  "chapters": [
    {
      "id": "1A2B3C4D5E6F7081",
      "title": "Welcome",
      "icon": "minecraft:oak_log",
      "shape": null,
      "images": [
        {
          "file": "assets/ftbquests/textures/a.png",
          "x": 1.0,
          "y": 2.0,
          "width": 2.0,
          "height": 1.0,
          "rotation": 0.0
        }
      ],
      "quests": [
        {
          "id": "0000000000000001",
          "title": "Getting started",
          "subtitle": null,
          "description": "Chop a tree.",
          "icon": "minecraft:oak_log",
          "tasks": [
            {
              "id": "00000000000000A1",
              "kind": "item",
              "item": "minecraft:oak_log",
              "count": 16,
              "title": null
            }
          ],
          "dependencies": [],
          "needs": "all_done",
          "x": 0.0,
          "y": -1.5,
          "size": 1.0,
          "shape": null,
          "hidden": false,
          "optional": false
        }
      ]
    }
  ]
}
```

- No other fields. `title`, `subtitle`, `description`, `icon`, `shape`, `item` may be
  `null` or left out; `images`, `tasks`, `dependencies`, `hidden`, `optional` may be left out.
- Ids (chapters, quests, tasks, dependencies): 16 upper-case hex digits, as FTB Quests'
  ids padded with zeros. Each chapter and quest once in the book.
- Words: one line of 1 to 200 characters, already clean: no control or direction
  characters, no line breaks, no spaces at either end or two in a row.
- Items: `namespace:path`, lower-case letters, digits and `_ - .`, `/` between the path's
  parts, none of them empty, `.` or `..`, at most 256 bytes.
- `kind`: empty or up to 64 of lower-case letters, digits and `_ : . -`. `shape`: 1 to 32
  lower-case letters and `_`. `needs`: `all_done`, `one_done`, `all_started` or
  `one_started`.
- Numbers: places from -10,000 to 10,000, a quest's `size` from 0.25 to 4, a picture's
  `width` and `height` from 0.1 to 64, `rotation` from -360 to 360, a task's `count` from 1
  to 10^12.
- At most 200 chapters, 5,000 quests in the book (at least one), 64 tasks and 64
  dependencies a quest, 64 pictures a chapter. A picture's `file` is
  `assets/<namespace>/<path>.png`.

The service answers `{"book": "<sha256 of the body>", "quests": <count>}`.

## A member's progress

`PUT /v1/sessions/{session}/quests/progress`, at most once a minute a member (a sooner one
answers `{"kept": false}`):

```json
{
  "nick": "Bob",
  "book": "<sha256 the book's answer gave>",
  "team": "0a1b2c3d",
  "done": "<bitmap>",
  "started": "<bitmap>",
  "tasks": { "00000000000000A1": 7 }
}
```

- A bitmap has one bit a quest of the book, in its order (chapters in turn, the quests of
  each in turn): bit `i % 8` of byte `i / 8`, nothing past the last quest, in unpadded
  base64url.
- `team`: 1 to 32 lower-case hex digits that the host makes of the member's FTB team, the
  same for members of one team; never the team's own UUID. `null` when unknown.
- `tasks`: how far tasks short of done got, at most 256, each from 1 to 10^12.
- A progress counted in another book than the one kept is refused with `book_missing`: the
  host sends the book first. A new book drops every member's progress.

Members read `GET /v1/rooms/{room}/quests`
(`{"shared": bool, "book": {"sha256", "quests", "at"} | null, "players": [{"nick", "team", "done", "started", "tasks", "count", "at"}]}`,
active members only) and the book itself at `GET /v1/rooms/{room}/quests/book`.

The owner keeps the quests to the host's launcher with `PUT /v1/rooms/{room}/quests/shared`
`{"shared": false}`: the book and every member's progress go, `shared` reads false (and the
room's `questsShared`), and the host's book and progress are refused with `quests_off` until
the owner sends `{"shared": true}`. A launcher that reads `shared: false` sends nothing.
