// The editor's document: exactly the text of the form's text area.
//
// CodeMirror splits lines on `\n`, `\r\n` and `\r` and joins them back with
// `\n`, unless told which separator the text uses. The separator is found
// once at load; a text whose line endings are mixed cannot be given back
// byte for byte, so it stays in the plain text area.

import { EditorState } from "@codemirror/state";

/**
 * Line separator of a text: "\n", "\r\n", or null when the endings are
 * mixed (or a lone "\r" is found). A text without line break uses "\n".
 */
export function lineSeparator(text) {
  const crlf = (text.match(/\r\n/g) ?? []).length;
  const lf = (text.match(/\n/g) ?? []).length - crlf;
  const cr = (text.match(/\r/g) ?? []).length - crlf;
  if (cr > 0 || (crlf > 0 && lf > 0)) return null;
  return crlf > 0 ? "\r\n" : "\n";
}

/**
 * Editor state for a text, or null if the editor cannot give it back
 * unchanged (the page then keeps the plain text area).
 */
export function createState(text, extensions = []) {
  const separator = lineSeparator(text);
  if (separator === null) return null;
  const state = EditorState.create({
    doc: text,
    extensions: [EditorState.lineSeparator.of(separator), extensions],
  });
  return documentText(state) === text ? state : null;
}

/** The text of a state, with its own line separator. */
export function documentText(state) {
  return state.sliceDoc(0, state.doc.length);
}
