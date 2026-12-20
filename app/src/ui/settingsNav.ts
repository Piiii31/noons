// The sections of the Settings page, and which one the side list points at.

export const SECTIONS = [
  { id: "appearance", name: "Appearance" },
  { id: "defaults", name: "Folders and defaults" },
  { id: "notifications", name: "Notifications" },
  { id: "providers", name: "Other models" },
  { id: "accounts", name: "Accounts" },
  { id: "spending", name: "Spending" },
  { id: "github", name: "GitHub" },
  { id: "developer", name: "Developer" },
  { id: "data", name: "Data" },
  { id: "about", name: "About" },
] as const;

/**
 * The section to point at: the last one whose top has reached the top of the page,
 * give or take a little. `atEnd` means the page cannot scroll further, so the last
 * section is the one, even if it is short.
 */
export function activeSection(sections: { id: string; top: number }[], atEnd = false, near = 120): string {
  if (sections.length === 0) return "";
  if (atEnd) return sections[sections.length - 1].id;
  let found = sections[0].id;
  for (const section of sections) if (section.top <= near) found = section.id;
  return found;
}
