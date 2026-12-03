// APP-151: the canvas reports a middle click (a middle press released without
// a pan); the board relays it as one document event and focus opens from it.
// One module owns the name so the sender and the listener cannot drift apart.

export const MIDDLE_CLICK_EVENT = 'forma:canvas-middle-click';

export type MiddleClickDetail = { target: Element };

/** The canvas's `onMiddleClick`: tells the page which element was clicked. */
export function relayMiddleClick(document_: Pick<Document, 'dispatchEvent'>): (target: Element) => void {
  return (target) => {
    document_.dispatchEvent(new CustomEvent<MiddleClickDetail>(MIDDLE_CLICK_EVENT, { detail: { target } }));
  };
}
