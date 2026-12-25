import type { SystemSummary, ZoomPresetLevel } from "../../engine/types.ts";

export interface AtlasHandlers {
  readonly warpToPreset: (systemIndex: number, planetIndex: number, level: ZoomPresetLevel) => void;
  readonly closePopover: () => void;
  readonly announce: (message: string) => void;
}

export interface AtlasView {
  setActive(systemIndex: number, planetIndex: number): void;
}

export function renderAtlasView(
  list: HTMLElement,
  systems: readonly SystemSummary[],
  handlers: AtlasHandlers,
  signal: AbortSignal,
): AtlasView {
  list.replaceChildren();

  for (const sys of systems) {
    const block = document.createElement("article");
    block.className = "system-block";

    const head = document.createElement("div");
    head.className = "system-head";

    const titleRow = document.createElement("div");
    titleRow.className = "system-title-row";

    const starDot = document.createElement("span");
    starDot.className = "star-dot";
    starDot.style.backgroundColor = sys.star_color_hex;
    starDot.style.color = sys.star_color_hex;

    const nameEl = document.createElement("span");
    nameEl.className = "system-name";
    nameEl.textContent = sys.name;

    titleRow.append(starDot, nameEl);

    const meta = document.createElement("span");
    meta.className = "system-meta";
    meta.textContent = sys.sector;

    head.append(titleRow, meta);

    const rows = document.createElement("div");
    rows.className = "planet-rows";

    for (const planet of sys.planets) {
      const row = document.createElement("div");
      row.className = "planet-row";
      row.dataset["sys"] = String(sys.index);
      row.dataset["planet"] = String(planet.index);

      const info = document.createElement("div");
      info.className = "planet-info";

      const nameLine = document.createElement("div");
      nameLine.className = "planet-name-line";

      const swatch = document.createElement("span");
      swatch.className = "planet-swatch";
      swatch.style.backgroundColor = planet.accent_hex;

      const pName = document.createElement("span");
      pName.textContent = planet.is_moon ? `↳ ${planet.name}` : planet.name;

      nameLine.append(swatch, pName);

      const tag = document.createElement("span");
      tag.className = "planet-tag";
      tag.textContent = `${planet.archetype_label}${planet.has_rings ? " · Ringed" : ""}`;

      info.append(nameLine, tag);

      const actions = document.createElement("div");
      actions.className = "planet-actions";

      for (const action of planet.actions) {
        const actionBtn = document.createElement("button");
        actionBtn.type = "button";
        actionBtn.className = action.is_primary ? "atlas-action primary" : "atlas-action";
        actionBtn.textContent = action.label;
        actionBtn.addEventListener(
          "click",
          () => {
            handlers.warpToPreset(sys.index, planet.index, action.preset_level);
            handlers.closePopover();
            handlers.announce(action.announcement);
          },
          { signal },
        );
        actions.append(actionBtn);
      }

      row.append(info, actions);
      rows.append(row);
    }

    block.append(head, rows);
    list.append(block);
  }

  return {
    setActive(systemIndex: number, planetIndex: number): void {
      list.querySelectorAll<HTMLDivElement>(".planet-row").forEach((row) => {
        const active =
          Number(row.dataset["sys"]) === systemIndex &&
          Number(row.dataset["planet"]) === planetIndex;
        row.classList.toggle("is-active", active);
        if (active) {
          row.setAttribute("aria-current", "true");
        } else {
          row.removeAttribute("aria-current");
        }
      });
    },
  };
}
