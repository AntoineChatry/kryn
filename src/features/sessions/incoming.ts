import { getCurrentWebview } from "@tauri-apps/api/webview";
import { type RefObject, useEffect, useRef, useState } from "react";
import { ipc, type PickedAttachments } from "@/lib/ipc";

/** That of the backend (`MAX_IMAGE_BYTES`). */
const MAX_IMAGE_BYTES = 5 * 1024 * 1024;

/** A PNG of a large screen may be too heavy: as a JPEG it is not. */
async function light(image: Blob): Promise<Blob> {
  if (image.size <= MAX_IMAGE_BYTES) return image;
  const bitmap = await createImageBitmap(image);
  const canvas = new OffscreenCanvas(bitmap.width, bitmap.height);
  canvas.getContext("2d")!.drawImage(bitmap, 0, 0);
  bitmap.close();
  return canvas.convertToBlob({ type: "image/jpeg", quality: 0.9 });
}

async function base64(blob: Blob): Promise<string> {
  const url = await new Promise<string>((done, fail) => {
    const reader = new FileReader();
    reader.onload = () => done(reader.result as string);
    reader.onerror = () => fail(reader.error);
    reader.readAsDataURL(blob);
  });
  return url.slice(url.indexOf(",") + 1);
}

/** What to attach from the clipboard; `null`: a text, to paste as usual. */
export function pasted(data: DataTransfer): (() => Promise<PickedAttachments>) | null {
  // A spreadsheet or a web page gives its picture too: the text is what is wanted.
  if (data.files.length === 0 || data.types.includes("text/plain")) return null;
  // Now: the list is emptied after the event.
  const images = [...data.files].filter((f) => f.type.startsWith("image/"));
  return async () => {
    const copied = await ipc.attachmentsClipboard();
    if (copied.files.length > 0 || copied.errors.length > 0 || copied.locked.length > 0) return copied;
    const files = [];
    for (const image of images) files.push(await ipc.attachmentsImage(await base64(await light(image))));
    return { files, errors: [], locked: [] };
  };
}

/** Files dropped on the conversation around `inside`. Returns whether they are being held over it. */
export function useFileDrop(inside: RefObject<HTMLElement | null>, onDrop: (paths: string[]) => void): boolean {
  const [over, setOver] = useState(false);
  const drop = useRef(onDrop);
  useEffect(() => void (drop.current = onDrop));
  useEffect(() => {
    const here = ({ x, y }: { x: number; y: number }) => {
      const under = document.elementFromPoint(x / devicePixelRatio, y / devicePixelRatio);
      return !!under && !!inside.current?.closest("[data-conversation]")?.contains(under);
    };
    const listening = getCurrentWebview().onDragDropEvent(({ payload: p }) => {
      setOver((p.type === "enter" || p.type === "over") && here(p.position));
      if (p.type === "drop" && here(p.position)) drop.current(p.paths);
    });
    return () => void listening.then((stop) => stop());
  }, [inside]);
  return over;
}
