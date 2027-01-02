import { useEffect, useState } from "react";

export type DeviceFilterScope = "home" | "timeline" | "categories";

function storageKey(scope: DeviceFilterScope): string {
  return `timetrace:device-filter:${scope}`;
}

export function readRememberedDeviceId(scope: DeviceFilterScope): string {
  try {
    const raw = window.localStorage.getItem(storageKey(scope));
    const trimmed = raw?.trim();
    return trimmed ? trimmed : "all";
  } catch {
    return "all";
  }
}

export function writeRememberedDeviceId(scope: DeviceFilterScope, deviceId: string): void {
  try {
    const trimmed = deviceId.trim();
    window.localStorage.setItem(storageKey(scope), trimmed || "all");
  } catch {
    // ignore storage quota or privacy-mode errors
  }
}

export function useRememberedDeviceId(scope: DeviceFilterScope) {
  const [selectedDeviceId, setSelectedDeviceId] = useState<string>(() =>
    readRememberedDeviceId(scope),
  );

  useEffect(() => {
    writeRememberedDeviceId(scope, selectedDeviceId);
  }, [scope, selectedDeviceId]);

  return [selectedDeviceId, setSelectedDeviceId] as const;
}
