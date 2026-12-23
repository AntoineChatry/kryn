import { t } from "@/i18n";
import type { GitPlace } from "@/lib/ipc";
import { useDrafts } from "@/stores/drafts";

/** Says how many texts of the Files screen are lost with these places. */
export function UnsavedTexts({ of }: { of: (place: GitPlace) => boolean }) {
  const count = useDrafts((s) => [...s.unsaved].filter((file) => of(s.byFile[file].place)).length);
  return count > 0 && <p className="text-xs text-warn">{t("files.deleteUnsaved", { count })}</p>;
}
