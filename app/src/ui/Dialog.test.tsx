import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { Dialog } from "./Dialog";
import { Workflow } from "./icons";

it("has a close button only when it may be put away, and its line is read with its title", () => {
  const draw = (onClose?: () => void) =>
    renderToStaticMarkup(<Dialog title="Open it?" icon={Workflow} about="Opening it runs nothing." onClose={onClose} actions={null} />);
  expect(draw()).not.toContain('aria-label="Close"');
  expect(draw(() => {})).toContain('aria-label="Close"');
  const id = /aria-describedby="([^"]+)"/.exec(draw())?.[1];
  expect(draw()).toContain(`id="${id}" class="dialog-about selectable">Opening it runs nothing.`);
});
