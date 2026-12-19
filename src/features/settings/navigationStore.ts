import { create } from "zustand";
import type { SettingsSection } from "../../lib/errors";

export type AppView = "library" | "reader" | "settings";

export interface SettingsSectionDefinition {
  id: SettingsSection;
  label: string;
}

export const SETTINGS_SECTIONS: SettingsSectionDefinition[] = [
  { id: "general", label: "通用" },
  { id: "providers", label: "供应商与模型" },
  { id: "obsidian", label: "Obsidian" },
  { id: "cache", label: "缓存与数据" },
  { id: "backup", label: "备份与恢复" },
  { id: "privacy", label: "隐私与关于" },
];

export interface ReaderViewState {
  paperId: string | null;
  pageIndex: number;
  viewMode: "original" | "bilingual" | "translated";
  zoom: number | null;
}

interface NavigationStore {
  view: AppView;
  settingsSection: SettingsSection;
  returnView: "library" | "reader";
  readerState: ReaderViewState;
  openSettings: (section?: SettingsSection) => void;
  closeSettings: () => void;
  returnToLibraryAfterRestore: () => void;
  setSettingsSection: (section: SettingsSection) => void;
  openReader: (paperId: string) => void;
  updateReaderState: (partial: Partial<ReaderViewState>) => void;
  reset: () => void;
}

const initialReaderState: ReaderViewState = {
  paperId: null,
  pageIndex: 0,
  viewMode: "bilingual",
  zoom: null,
};

const initialState = {
  view: "library" as AppView,
  settingsSection: "providers" as SettingsSection,
  returnView: "library" as "library" | "reader",
  readerState: initialReaderState,
};

export const useNavigationStore = create<NavigationStore>((set, get) => ({
  ...initialState,
  openSettings: (section) => {
    const current = get();
    if (current.view === "settings") {
      if (section) set({ settingsSection: section });
      return;
    }
    set({
      view: "settings",
      returnView: current.view === "reader" ? "reader" : "library",
      settingsSection: section ?? current.settingsSection,
    });
  },
  closeSettings: () => {
    const current = get();
    if (current.view !== "settings") return;
    set({ view: current.returnView });
  },
  returnToLibraryAfterRestore: () =>
    set({
      view: "library",
      returnView: "library",
      readerState: { ...initialReaderState },
    }),
  setSettingsSection: (section) => set({ settingsSection: section }),
  openReader: (paperId) =>
    set((state) => ({
      view: "reader",
      readerState: { ...state.readerState, paperId },
    })),
  updateReaderState: (partial) =>
    set((state) => ({
      readerState: { ...state.readerState, ...partial },
    })),
  reset: () =>
    set({
      view: "library",
      settingsSection: "providers",
      returnView: "library",
      readerState: { ...initialReaderState },
    }),
}));
