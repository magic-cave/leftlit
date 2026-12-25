// In order: a control sequence such as a colour or a line erase, a string sequence such as a link or a window
// title, and any shorter one. A sequence cut off by the end of its line is removed as well.
const ESCAPE_CODES = /\u001b(?:\[[0-?]*[ -/]*(?:[@-~]|$)|[\]PX^_][^\u0007\u001b]*(?:\u0007|\u001b\\)?|[ -/]*[0-~]?)/g;

/** A log line without the terminal codes a tool writes when it is told to force colours. */
export const stripEscapeCodes = (line: string): string => line.replace(ESCAPE_CODES, '');
