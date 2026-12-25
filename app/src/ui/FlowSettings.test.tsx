import { renderToStaticMarkup } from "react-dom/server";
import { expect, it } from "vitest";
import { emptyFlow } from "../flow/graph";
import { FlowSettings } from "./FlowSettings";

it("holds the model of the steps that have none of their own, and says it is for every flow", () => {
  const html = renderToStaticMarkup(
    <FlowSettings
      flow={emptyFlow()}
      path={null}
      folder="C:/work"
      stepsModel="opus"
      onStepsModel={() => {}}
      onChange={() => {}}
    />,
  );
  expect(html).toMatch(/aria-label="Model of the steps".*?>Opus/s);
  expect(html).toContain("in every flow");
});
