import { useCallback, useEffect, useRef, useState } from 'react';
import type {
  ControlAction,
  DeviceConfig,
  DeviceInfo,
  LogicFrame,
  ScopeFrame,
  WsServerMessage,
} from '../types';

export interface DeviceStreamState {
  connected: boolean;
  info: DeviceInfo | null;
  config: DeviceConfig | null;
  scopeFrame: ScopeFrame | null;
  logicFrame: LogicFrame | null;
  notice: string | null;
  fps: number;
  sendControl: (action: ControlAction) => void;
  sendConfig: (config: DeviceConfig) => void;
}

export function useDeviceStream(deviceId: string | null): DeviceStreamState {
  const [connected, setConnected] = useState(false);
  const [info, setInfo] = useState<DeviceInfo | null>(null);
  const [config, setConfig] = useState<DeviceConfig | null>(null);
  const [scopeFrame, setScopeFrame] = useState<ScopeFrame | null>(null);
  const [logicFrame, setLogicFrame] = useState<LogicFrame | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [fps, setFps] = useState(0);

  const wsRef = useRef<WebSocket | null>(null);
  const frameCountRef = useRef(0);

  useEffect(() => {
    const timer = window.setInterval(() => {
      setFps(frameCountRef.current);
      frameCountRef.current = 0;
    }, 1000);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    if (!deviceId) {
      setConnected(false);
      return;
    }

    let cancelled = false;
    let reconnectTimer: number | null = null;

    const connect = () => {
      if (cancelled) return;
      const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
      const url = `${proto}//${window.location.host}/ws/devices/${encodeURIComponent(deviceId)}`;
      const ws = new WebSocket(url);
      wsRef.current = ws;

      ws.onopen = () => {
        if (!cancelled) setConnected(true);
      };

      ws.onmessage = (evt) => {
        if (cancelled) return;
        try {
          const msg: WsServerMessage = JSON.parse(evt.data);
          if (msg.event === 'state') {
            setInfo(msg.info);
            setConfig(msg.config);
          } else if (msg.event === 'scope_frame') {
            frameCountRef.current += 1;
            setScopeFrame(msg);
          } else if (msg.event === 'logic_frame') {
            frameCountRef.current += 1;
            setLogicFrame(msg);
          } else if (msg.event === 'notice') {
            setNotice(msg.message);
          }
        } catch {
          // Ignore malformed packets
        }
      };

      ws.onclose = () => {
        if (!cancelled) {
          setConnected(false);
          reconnectTimer = window.setTimeout(connect, 1500);
        }
      };

      ws.onerror = () => {
        ws.close();
      };
    };

    setScopeFrame(null);
    setLogicFrame(null);
    setNotice(null);
    connect();

    return () => {
      cancelled = true;
      if (reconnectTimer !== null) window.clearTimeout(reconnectTimer);
      wsRef.current?.close();
      wsRef.current = null;
    };
  }, [deviceId]);

  const sendControl = useCallback((action: ControlAction) => {
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ cmd: 'control', action }));
    }
  }, []);

  const sendConfig = useCallback((nextConfig: DeviceConfig) => {
    setConfig(nextConfig);
    const ws = wsRef.current;
    if (ws && ws.readyState === WebSocket.OPEN) {
      ws.send(JSON.stringify({ cmd: 'config', config: nextConfig }));
    }
  }, []);

  return {
    connected,
    info,
    config,
    scopeFrame,
    logicFrame,
    notice,
    fps,
    sendControl,
    sendConfig,
  };
}
