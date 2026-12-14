import { expect, test } from "vitest";
import { embeddedPicture, noteCover } from "../note-picture";

const pixel =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNkYAAAAAYAAjCB0C8AAAAASUVORK5CYII=";
const picture = `![Plan (top)](${pixel})`;

test("an image pasted into the empty title of a fresh note is its cover", () => {
  const source = `# ![](${pixel})\n`;
  expect(noteCover(source)).toEqual({ src: pixel, alt: "" });
  expect(noteCover(`## ${picture} Title\n\n![](${pixel})`)).toEqual({
    src: pixel,
    alt: "Plan (top)",
  });
});

test("a cover can follow the title without consuming the caption", () => {
  const withCaption = `${picture} East wing`;
  expect(noteCover(`# Directions\r\n\r\n${withCaption}`)).toEqual({
    src: pixel,
    alt: "Plan (top)",
  });
  expect(noteCover(picture)).toEqual(embeddedPicture(picture));
  expect(embeddedPicture(withCaption)).toBeNull();
});

test("code, later images, external sources and invalid PNGs have no cover", () => {
  for (const note of [
    `    ${picture}`,
    `~~~\n${picture}\n~~~`,
    `Text\n\n${picture}`,
    "![photo](https://example.test/a.png)",
    "![photo](file:///a.png)",
    "![photo](data:image/svg+xml;base64,YQ==)",
    "![photo](data:image/png;base64,QQ==)",
    picture.slice(0, -1),
    picture + "x".repeat(1024 * 1024),
  ])
    expect(noteCover(note)).toBeNull();
});
