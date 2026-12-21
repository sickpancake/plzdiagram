import { invoke } from "@tauri-apps/api/core";
import type { ResolvedLayout } from "./generated/layout";

export interface Issue {
  code: string;
  path: string;
  message: string;
  hint: string;
}

export interface CommandError {
  code: string;
  message: string;
  issues: Issue[];
}

export interface Example {
  id: string;
  title: string;
  source: string;
}

export interface CatalogProperty {
  name: string;
  argument: string;
  choices: string[];
}

export interface CatalogPart {
  domain: string;
  kind: string;
  ports: string[];
  properties: CatalogProperty[];
}

export interface OperatingPartValues {
  id: string;
  voltageV?: number;
  currentA?: number;
}

export interface OperatingPointValues {
  status: "incomplete" | "short" | "complete";
  parts: OperatingPartValues[];
  wireVoltages: (number | null)[];
  loadResistanceOhm?: number;
  suppliedPowerW?: number;
  absorbedPowerW?: number;
}


export interface DrawingOptions {
  measurements: boolean;
  showTitle: boolean;
  highContrast: boolean;
  largeText: boolean;
}

export interface SpecFile {
  path: string;
  source: string;
}

export const exportLayout = (source: string) =>
  invoke<string | null>("export_layout", { source });
export const exportPdf = (source: string, options: DrawingOptions) =>
  invoke<string | null>("export_pdf", { source, options });
export const exportPng = (source: string, options: DrawingOptions) =>
  invoke<string | null>("export_png", { source, options });
export const exportSvg = (source: string, options: DrawingOptions) =>
  invoke<string | null>("export_svg", { source, options });
export const listCatalog = () => invoke<CatalogPart[]>("list_catalog");
export const openSpecFile = () => invoke<SpecFile | null>("open_spec_file");
export const openSpecPath = (path: string) => invoke<SpecFile>("open_spec_path", { path });
export const operatingPoint = (source: string) =>
  invoke<OperatingPointValues>("operating_point", { source });
export const listExamples = () => invoke<Example[]>("list_examples");
export const validateSpec = (source: string) =>
  invoke<Issue[]>("validate_spec", { source });
export const renderSvg = (source: string, options: DrawingOptions) =>
  invoke<string>("render_svg", { source, options });
export const resolveLayout = (source: string) =>
  invoke<ResolvedLayout>("resolve_layout", { source });
export const saveSpecFile = (source: string, path?: string) =>
  invoke<string | null>("save_spec_file", { source, path });

export function commandError(error: unknown): CommandError {
  if (
    typeof error === "object" &&
    error !== null &&
    "message" in error &&
    typeof error.message === "string"
  ) {
    const maybe = error as Partial<CommandError>;
    return {
      code: typeof maybe.code === "string" ? maybe.code : "command_failed",
      message: typeof maybe.message === "string" ? maybe.message : String(error),
      issues: Array.isArray(maybe.issues) ? maybe.issues : [],
    };
  }
  return {
    code: "command_failed",
    message: error instanceof Error ? error.message : String(error),
    issues: [],
  };
}
