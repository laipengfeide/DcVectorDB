// 首次使用模型时会下载几百 MB，轮询后端进度让按钮显示百分比，
// 否则用户只能看着一个静止的「正在加载模型」以为卡死。
import { useEffect, useState } from "react";
import { getModelDownloadProgress } from "./api";
import type { ModelDownloadProgress } from "./types";

export function useModelDownload(active: boolean): ModelDownloadProgress | null {
  const [progress, setProgress] = useState<ModelDownloadProgress | null>(null);

  useEffect(() => {
    if (!active) {
      setProgress(null);
      return;
    }
    let alive = true;
    const tick = async () => {
      try {
        const p = await getModelDownloadProgress();
        // 下载已结束（进入 ONNX 加载阶段）就不再显示百分比。
        if (alive) setProgress(p.active ? p : null);
      } catch {
        // 轮询失败忽略，下一次继续
      }
    };
    tick();
    const id = window.setInterval(tick, 400);
    return () => {
      alive = false;
      window.clearInterval(id);
    };
  }, [active]);

  return progress;
}
