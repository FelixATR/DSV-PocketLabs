import React, { useCallback, useEffect, useMemo, useState } from 'react';
import { LogicPane } from './components/LogicPane';
import { ScopePane } from './components/ScopePane';
import type { DeviceInfo, FirmwareInventory, LayoutMode } from './types';

function pickInitialLayout(): LayoutMode {
  if (typeof window !== 'undefined' && window.innerWidth < 820) {
    return 'tabs';
  }
  return 'split-tb';
}

export const App: React.FC = () => {
  const [devices, setDevices] = useState<DeviceInfo[]>([]);
  const [firmware, setFirmware] = useState<FirmwareInventory | null>(null);
  const [layout, setLayout] = useState<LayoutMode>(pickInitialLayout);
  const [activeTabId, setActiveTabId] = useState<string>('');
  const [paneAId, setPaneAId] = useState<string>('');
  const [paneBId, setPaneBId] = useState<string>('');
  const [busy, setBusy] = useState(false);

  const loadState = useCallback(async () => {
    const [devRes, fwRes] = await Promise.all([
      fetch('/api/devices'),
      fetch('/api/firmware'),
    ]);
    if (devRes.ok) {
      const list: DeviceInfo[] = await devRes.json();
      setDevices(list);

      // Prefer physical USB devices over demo devices when selecting defaults
      const preferredScope =
        list.find((d) => d.kind === 'scope_u3_p100' && !d.is_demo) ??
        list.find((d) => d.kind === 'scope_u3_p100');
      const preferredLogic =
        list.find((d) => d.kind === 'logic_u3_pro16' && !d.is_demo) ??
        list.find((d) => d.kind === 'logic_u3_pro16');

      setPaneAId((prev) =>
        list.some((d) => d.id === prev) ? prev : preferredScope?.id ?? list[0]?.id ?? '',
      );
      setPaneBId((prev) =>
        list.some((d) => d.id === prev)
          ? prev
          : preferredLogic?.id ?? list[1]?.id ?? list[0]?.id ?? '',
      );
      setActiveTabId((prev) =>
        list.some((d) => d.id === prev) ? prev : preferredScope?.id ?? list[0]?.id ?? '',
      );
    }
    if (fwRes.ok) {
      setFirmware(await fwRes.json());
    }
  }, []);

  useEffect(() => {
    void loadState();
  }, [loadState]);

  const rescanUsb = async () => {
    setBusy(true);
    try {
      await fetch('/api/devices/rescan', { method: 'POST' });
      await loadState();
    } finally {
      setBusy(false);
    }
  };

  const controlAll = async (endpoint: '/api/arm-all' | '/api/stop-all') => {
    setBusy(true);
    try {
      const res = await fetch(endpoint, { method: 'POST' });
      if (res.ok) setDevices(await res.json());
    } finally {
      setBusy(false);
    }
  };

  const deviceMap = useMemo(
    () => new Map(devices.map((d) => [d.id, d])),
    [devices],
  );

  const fwVerifiedCount = firmware?.entries.filter((e) => e.verified).length ?? 0;
  const fwTotalCount = firmware?.entries.length ?? 2;
  const physicalCount = devices.filter((d) => !d.is_demo).length;

  const renderDevicePane = (dev: DeviceInfo | undefined) => {
    if (!dev) {
      return (
        <div className="empty-pane">
          Select a device above or connect your DSLogic U3Pro16 / DSCope U3P100.
        </div>
      );
    }
    return dev.kind === 'scope_u3_p100' ? (
      <ScopePane key={dev.id} device={dev} />
    ) : (
      <LogicPane key={dev.id} device={dev} />
    );
  };

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <span className="brand-mark">◈</span>
          <div>
            <h1>DSV-PocketLabs</h1>
            <p className="brand-sub">DSLogic U3Pro16 · DSCope U3P100</p>
          </div>
        </div>

        <div className="layout-switcher" role="group" aria-label="Workspace layout">
          <button
            className={`btn btn-sm ${layout === 'tabs' ? 'btn-primary' : ''}`}
            onClick={() => setLayout('tabs')}
          >
            Tabs
          </button>
          <button
            className={`btn btn-sm ${layout === 'split-lr' ? 'btn-primary' : ''}`}
            onClick={() => setLayout('split-lr')}
          >
            Split L/R
          </button>
          <button
            className={`btn btn-sm ${layout === 'split-tb' ? 'btn-primary' : ''}`}
            onClick={() => setLayout('split-tb')}
          >
            Split T/B
          </button>
        </div>

        <div className="topbar-actions">
          <button
            className="btn btn-sm btn-go"
            disabled={busy}
            onClick={() => controlAll('/api/arm-all')}
          >
            Arm Both
          </button>
          <button
            className="btn btn-sm"
            disabled={busy}
            onClick={() => controlAll('/api/stop-all')}
          >
            Stop All
          </button>
          <button className="btn btn-sm" disabled={busy} onClick={rescanUsb}>
            Rescan USB ({physicalCount})
          </button>
          <span
            className={`badge ${
              fwVerifiedCount === fwTotalCount ? 'badge-ok' : 'badge-warn'
            }`}
            title="SHA-256 verified FPGA bitstreams in firmware cache"
          >
            FW {fwVerifiedCount}/{fwTotalCount}
          </span>
        </div>
      </header>

      {layout === 'tabs' ? (
        <div className="tab-strip">
          {devices.map((dev) => (
            <button
              key={dev.id}
              className={`tab-btn ${activeTabId === dev.id ? 'tab-active' : ''}`}
              onClick={() => setActiveTabId(dev.id)}
            >
              <span>{dev.name}</span>
              <span className="badge badge-speed">{dev.usb_speed_label}</span>
            </button>
          ))}
        </div>
      ) : (
        <div className="split-selector-bar">
          <label className="ctrl">
            <span>{layout === 'split-lr' ? 'Left Pane' : 'Top Pane'}</span>
            <select value={paneAId} onChange={(e) => setPaneAId(e.target.value)}>
              {devices.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.name} [{d.usb_speed_label}]
                </option>
              ))}
            </select>
          </label>
          <label className="ctrl">
            <span>{layout === 'split-lr' ? 'Right Pane' : 'Bottom Pane'}</span>
            <select value={paneBId} onChange={(e) => setPaneBId(e.target.value)}>
              {devices.map((d) => (
                <option key={d.id} value={d.id}>
                  {d.name} [{d.usb_speed_label}]
                </option>
              ))}
            </select>
          </label>
        </div>
      )}

      <main className={`workspace workspace-${layout}`}>
        {layout === 'tabs' ? (
          renderDevicePane(deviceMap.get(activeTabId))
        ) : (
          <>
            {renderDevicePane(deviceMap.get(paneAId))}
            {renderDevicePane(deviceMap.get(paneBId))}
          </>
        )}
      </main>
    </div>
  );
};
