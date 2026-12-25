// Talking to Noon: the keys, and what is done with words that were said or are read out.

/** The keys to hold while talking to Noon. `Settings` in Rust has the first one, and checks that each can be used. */
export const VOICE_KEYS = ["Ctrl+Shift+Space", "Ctrl+Alt+Space", "Alt+Shift+Space", "Ctrl+Shift+F9"] as const;

const STOP =
  /^(?:(?:hey )?noon )?(?:please )?(?:stop|stopp|cancel|arrête|arrete|annule|halt|abbrechen|para|detente|cancela|ferma|fermati|basta|annulla|pare)(?: (?:it|that|please|now|bitte|ça|maintenant))?$/u;

/** Whether these words only ask to stop what goes on. */
export const saysStop = (text: string): boolean =>
  STOP.test(
    text
      .toLowerCase()
      .replace(/[^\p{L}\p{M} ]/gu, " ")
      .replace(/ +/g, " ")
      .trim(),
  );

/** The most letters of an answer that are read out. */
const MOST = 600;

/** An answer as it is read out: its words without the signs around them. */
export function spoken(answer: string): string {
  const plain = answer
    .replace(/```[\s\S]*?(```|$)/g, "\n")
    .replace(/!\[[^\]]*\]\([^)]*\)/g, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/ ?\[\d+\]/g, "")
    .replace(/https?:\/\/\S+/g, "")
    .replace(/^\s*(?:#+|[-*>]|\d+\.)\s+/gm, "")
    .replace(/[*_`|~]/g, "");
  const lines = plain.split("\n").map((line) => line.trim());
  const all = lines
    .filter(Boolean)
    .map((line) => (/[.!?:;…]$/.test(line) ? line : `${line}.`))
    .join(" ");
  if (all.length <= MOST) return all;
  const cut = all.slice(0, MOST);
  const end = Math.max(cut.lastIndexOf(". "), cut.lastIndexOf("? "), cut.lastIndexOf("! "));
  return `${end > 0 ? cut.slice(0, end + 1) : cut.slice(0, cut.lastIndexOf(" "))} The rest is on the screen.`;
}

/** Small words that nearly every sentence of a language has. */
const SMALL: Record<string, string> = {
  en: "the and is are of to in it you that for with was",
  fr: "le les des est et une dans que vous pour pas sur sont avec",
  de: "der die das und ist nicht ein eine mit sie auf für den",
  es: "el los las y es una que por con para está del",
  it: "il gli è di che una per con non sono della",
  pt: "o os é um uma não com para você do da em",
};

/** The language of a text, by its small words. */
export function languageOf(text: string): string | null {
  const words = text.toLowerCase().split(/[^\p{L}]+/u);
  const counts = Object.entries(SMALL).map(([language, small]) => {
    const known = new Set(small.split(" "));
    return { language, count: words.filter((word) => known.has(word)).length };
  });
  const best = counts.reduce((one, other) => (other.count > one.count ? other : one));
  return best.count ? best.language : null;
}

const here = () => (typeof speechSynthesis === "undefined" ? [] : speechSynthesis.getVoices().filter((voice) => voice.localService));

/** Whether this computer has a voice of its own. Others would send the answer away. */
export const canRead = (): boolean => here().length > 0;

export const quiet = () => {
  if (typeof speechSynthesis !== "undefined") speechSynthesis.cancel();
};

export function readAloud(answer: string) {
  const text = spoken(answer);
  const language = languageOf(text) ?? navigator.language.slice(0, 2);
  const voices = here();
  const voice = voices.find((one) => one.lang.toLowerCase().startsWith(language)) ?? voices.find((one) => one.default) ?? voices[0];
  if (!text || !voice) return;
  const say = new SpeechSynthesisUtterance(text);
  say.voice = voice;
  say.lang = voice.lang;
  quiet();
  speechSynthesis.speak(say);
}
