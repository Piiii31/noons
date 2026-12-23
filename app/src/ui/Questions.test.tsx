import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { Questions, answersFor, writtenChoice } from "./Questions";

const questions = [
  {question:"Audience?", options:[{label:"Cafes"}, {label:"Bookshops"}]},
  {question:"Languages?", multiSelect:true, options:[{label:"French"}, {label:"Arabic"}]},
  {question:"Notes?"}
];
describe("Interactive decisions", () => {
  test("supports one choice, several choices, details and typed answers", () => {
    const result=answersFor(questions, [
      {selected:["Cafes"], note:" Only independents "},
      {selected:["French","Arabic"], note:""},
      {selected:[],note:"Use examples"}
    ]);
    expect(result).toEqual({"Audience?":"Cafes\nOnly independents","Languages?":"French, Arabic","Notes?":"Use examples"});
  });
  test("only converts a question followed by a short choice list", () => {
    expect(writtenChoice("Which format?\n1. CSV\n2. JSON")?.options?.[1].label).toBe("JSON");
    expect(writtenChoice("Instructions\n1. Start\n2. End")).toBeNull();
    expect(writtenChoice("Ready?\n\n```\n- a\n- b\n```")).toBeNull();
  });
  test("does not submit until the user responds", () => {
    const html=renderToStaticMarkup(<Questions input={{questions}} who="Codex" done={null}
      submit={async () => true} skip={() => {}}/>);
    expect(html).toContain('type="radio"');
    expect(html).toContain('type="checkbox"');
    expect(html).toContain("Write your own answer");
    expect(html).toMatch(/disabled=""[^>]*>Submit answers/);
    expect(html).toContain("Skip");
  });
});
