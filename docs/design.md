# How the screens are made

For whoever draws or changes a screen. The words are those of the [interface of the applications](https://github.com/bathynomos/bathynomos-apps/blob/main/docs/interface.md).

## One role, one element, one place

| Element | What it is for | Where it is made |
|---|---|---|
| Pill, white | Does what it says | `Painter::pill` |
| Pill, black | The one of its row that is on, or the main action of the page | `Pill::is_on` |
| Pill with two icons | Goes between two ways to see the same page; the black half is what is seen | `ways::halves` |
| Switch | Turns a setting on or off, which stays so | `settings::entry` |
| Round button | An action that its icon tells alone, or the way to a page | `icon_only` |
| Card | What can be chosen, over the page; a touch beside it takes it away | `Painter::card` |

- What does the same thing has the same shape, the same word and the same icon on every page.
- **An element never moves.** What cannot be used stays in its place, faded; a card grows from the side that has nothing.
- The way back is at the top left, and says “Back” wherever it leads. An action on the whole page is at the top right.
- What is shown, its order and its look are side by side, over the books and over what is listened to.
- What is long is cut in pages. Nothing scrolls but a comic in one strip, and there are no sliders but the place in a book or in a file.

## Words and icons

- Someone who sees a button for the first time knows what it does. There is no text to explain it: one stays only when something would be lost without it.
- An icon goes beside a word when it is recognized sooner than the word is read. It is from Phosphor, that of the applications where they have one, and stands for one thing only. It is never there to decorate.

## To change a screen

Pictures come before the code, with what is there today beside what is proposed. An element that is already there is not changed on the way to something else.
