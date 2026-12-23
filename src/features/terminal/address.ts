/** Without what may hold a token (`?token=…`): to display and to store. */
export const withoutToken = (url: string) => url.replace(/[?#].*$/, "");

/** What moves the cursor separates words; colours and titles do not. */
const plain = (text: string) =>
  text
    .replace(/\x1b\][^\x07\x1b]*(?:\x07|\x1b\\)/g, "")
    .replace(/\x1b\[[0-?]*[ -/]*([@-~])/g, (_, end) => (end === "m" ? "" : " "));

/** Followed by something else: the rest may come in the next piece. */
const ADDRESS = /https?:\/\/(?:localhost|127\.0\.0\.1|0\.0\.0\.0|\[::1?\])(?::\d{1,5})?(?:\/[^\s"'<>`()\x1b]*)?[.,;:]*(?=[\s"'<>`()])/i;

/** More than an address with its colours. */
const KEPT = 1000;

/** Finds the address that a development server writes when it starts: a server of this computer only. */
export class AddressReader {
  private readonly decoder = new TextDecoder();
  private text = "";
  private found = false;

  /** The first address, once. */
  read(bytes: Uint8Array): string | null {
    if (this.found) return null;
    this.text += this.decoder.decode(bytes, { stream: true });
    const address = ADDRESS.exec(plain(this.text))?.[0];
    if (!address) {
      this.text = this.text.slice(-KEPT);
      return null;
    }
    this.found = true;
    this.text = "";
    // "All the addresses of this computer" is not one that a page can be opened at.
    return address.replace(/[.,;:]+$/, "").replace(/\/\/(?:0\.0\.0\.0|\[::\])/, "//localhost");
  }
}
