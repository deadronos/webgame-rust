import type { SceneSummary } from "../../engine/types.ts";

export interface SceneHandlers {
  readonly launchScene: (sceneId: number) => void;
  readonly closePopover: () => void;
}

export interface SceneView {
  setActive(sceneId: number): void;
}

export function renderSceneView(
  list: HTMLElement,
  scenes: readonly SceneSummary[],
  handlers: SceneHandlers,
  signal: AbortSignal,
  initialActiveSceneId = scenes[0]?.id ?? -1,
): SceneView {
  list.replaceChildren();

  for (const scene of scenes) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = "scene-card";
    card.dataset["sceneId"] = String(scene.id);
    card.setAttribute("aria-pressed", String(scene.id === initialActiveSceneId));

    const title = document.createElement("span");
    title.className = "scene-card-title";
    const label = document.createElement("span");
    label.textContent = scene.name;
    const shortcut = document.createElement("span");
    shortcut.className = "scene-key";
    shortcut.textContent = scene.shortcut_label;
    title.append(label, shortcut);

    const desc = document.createElement("span");
    desc.className = "scene-card-desc";
    desc.textContent = scene.description;

    card.append(title, desc);
    card.addEventListener(
      "click",
      () => {
        handlers.launchScene(scene.id);
        handlers.closePopover();
      },
      { signal },
    );
    list.append(card);
  }

  return {
    setActive(sceneId: number): void {
      list.querySelectorAll<HTMLButtonElement>(".scene-card").forEach((card) => {
        const active = Number(card.dataset["sceneId"]) === sceneId;
        card.setAttribute("aria-pressed", String(active));
      });
    },
  };
}
