import { ImageUp, RotateCcw } from "lucide-react";
import { useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { t } from "@/i18n";
import type { AgentLook, AgentRole } from "@/lib/ipc";
import { cn } from "@/lib/utils";
import { AGENT_COLORS, AGENT_ICONS, AgentTile, roleColor } from "./identity";

/** Side of the image kept, in pixels: enough for the largest tile, small in the database. */
const SIZE = 64;

/** The picture made square (its middle) and small, as a PNG data URL. */
async function shrink(file: File): Promise<string> {
  const bitmap = await createImageBitmap(file);
  const side = Math.min(bitmap.width, bitmap.height);
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = SIZE;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("canvas");
  context.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, SIZE, SIZE);
  bitmap.close();
  return canvas.toDataURL("image/png");
}

/** Icon, colour and image of an agent; what is not chosen comes from its role. */
export function LookPicker({
  role,
  look,
  onChange,
}: {
  role: AgentRole;
  look: AgentLook;
  onChange(look: Partial<AgentLook>): void;
}) {
  const input = useRef<HTMLInputElement>(null);
  const [error, setError] = useState(false);
  const color = look.color ?? null;
  const swatch = "size-6 rounded-md ring-offset-2 ring-offset-background";

  const upload = async (file: File | undefined) => {
    if (!file) return;
    try {
      onChange({ image: await shrink(file) });
      setError(false);
    } catch {
      setError(true);
    }
  };

  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center gap-3">
        <AgentTile role={role} look={look} className="size-10" />
        <Button type="button" size="sm" variant="outline" onClick={() => input.current?.click()}>
          <ImageUp /> {t("agents.look.upload")}
        </Button>
        {look.image && (
          <Button type="button" size="sm" variant="ghost" onClick={() => onChange({ image: null })}>
            {t("agents.look.removeImage")}
          </Button>
        )}
        {(look.icon || look.color || look.image) && (
          <Button
            type="button"
            size="sm"
            variant="ghost"
            title={t("agents.look.resetHint")}
            onClick={() => onChange({ icon: null, color: null, image: null })}
          >
            <RotateCcw /> {t("agents.look.reset")}
          </Button>
        )}
        <input
          ref={input}
          type="file"
          accept="image/png,image/jpeg,image/webp,image/gif"
          className="hidden"
          onChange={(e) => {
            void upload(e.target.files?.[0]);
            e.target.value = "";
          }}
        />
      </div>
      {error && <p className="text-xs text-destructive">{t("agents.look.unreadable")}</p>}
      {look.image ? (
        <p className="text-xs text-muted-foreground">{t("agents.look.imageHint")}</p>
      ) : (
        <>
          <div className="flex flex-wrap gap-1" role="group" aria-label={t("agents.look.icon")}>
            {Object.entries(AGENT_ICONS).map(([name, Icon]) => (
              <button
                key={name}
                type="button"
                title={name}
                aria-pressed={look.icon === name}
                onClick={() => onChange({ icon: look.icon === name ? null : name })}
                className={cn(
                  "flex size-7 items-center justify-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground",
                  look.icon === name && "bg-primary/12 text-primary",
                )}
              >
                <Icon className="size-4" />
              </button>
            ))}
          </div>
          <div className="flex flex-wrap items-center gap-2" role="group" aria-label={t("agents.look.color")}>
            <button
              type="button"
              title={t("agents.look.roleColor")}
              aria-pressed={color === null}
              onClick={() => onChange({ color: null })}
              style={{ backgroundColor: roleColor(role) }}
              className={cn(swatch, color === null && "ring-2 ring-primary")}
            />
            {AGENT_COLORS.map((c) => (
              <button
                key={c}
                type="button"
                title={c}
                aria-pressed={color === c}
                onClick={() => onChange({ color: c })}
                style={{ backgroundColor: c }}
                className={cn(swatch, color === c && "ring-2 ring-primary")}
              />
            ))}
            <label
              title={t("agents.look.otherColor")}
              className={cn(
                swatch,
                "relative cursor-pointer overflow-hidden border border-dashed border-border",
                color !== null && !AGENT_COLORS.includes(color) && "ring-2 ring-primary",
              )}
              style={color !== null && !AGENT_COLORS.includes(color) ? { backgroundColor: color } : undefined}
            >
              <input
                type="color"
                value={color ?? "#5f7191"}
                onChange={(e) => onChange({ color: e.target.value })}
                className="absolute inset-0 cursor-pointer opacity-0"
              />
            </label>
          </div>
        </>
      )}
    </div>
  );
}
