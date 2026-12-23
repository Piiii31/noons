// The menu at the side: short (pictures only) or open (pictures and words).
// Until the person presses the button it follows the width of the window.

export type RailChoice = "auto" | "open" | "closed";

/** Whether only the pictures show. */
export const railCompact = (choice: RailChoice, narrow: boolean): boolean =>
  choice === "closed" || (choice === "auto" && narrow);

/** What one press of the button chooses: the other way from what is on screen now. */
export const railToggled = (choice: RailChoice, narrow: boolean): RailChoice =>
  railCompact(choice, narrow) ? "open" : "closed";

/** A choice read back from storage; anything unknown follows the window. */
export const choiceFrom = (raw: string | null): RailChoice =>
  raw === "open" || raw === "closed" ? raw : "auto";

/** The places gone through, for the back and forward buttons. */
export interface Trail<T> {
  places: T[];
  at: number;
}

/** Going somewhere new forgets what was ahead; staying where one is changes nothing. */
export const visit = <T>(trail: Trail<T>, place: T): Trail<T> =>
  trail.places[trail.at] === place
    ? trail
    : { places: [...trail.places.slice(0, trail.at + 1), place], at: trail.at + 1 };

export const stepAlong = <T>(trail: Trail<T>, by: 1 | -1): Trail<T> =>
  trail.places[trail.at + by] === undefined ? trail : { ...trail, at: trail.at + by };
