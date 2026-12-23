import { useCallback, useEffect, useRef, useState } from "react";
import { api, type ModelInfo, type ProviderStatus } from "../api";
import { catalogsToFetch } from "../flow/modelSearch";
import type { ProviderId } from "../flow/providers";

/** How long a list stands before it is asked for again. The program side keeps its own as long. */
const STANDS = 10 * 60_000;

/**
 * Counts up when every program and provider is to be asked for its models again: when told to, and
 * when the person comes back to the window or turns to another `page` after a while. New models
 * come while Noon stays open.
 */
export function useModelRounds(page: string): [number, () => void] {
  const [round, setRound] = useState(0);
  const last = useRef(Date.now());
  const again = useCallback(() => {
    last.current = Date.now();
    setRound((n) => n + 1);
  }, []);
  useEffect(() => {
    const back = () => {
      if (Date.now() - last.current >= STANDS) again();
    };
    back();
    window.addEventListener("focus", back);
    return () => window.removeEventListener("focus", back);
  }, [again, page]);
  return [round, again];
}

/**
 * The model lists of the providers the person has a key for, and of a server on this computer
 * whose model is in use (`inUse`), fetched once for each `refresh`, so the pickers can offer real
 * models and not only the ones saved, and say what each reads. When one fails to load, the one
 * before it stands, and it is tried again the next time the statuses change.
 */
export function useCatalogs(statuses: ProviderStatus[], inUse: ProviderId[] = [], refresh = 0): Record<string, ModelInfo[]> {
  const [lists, setLists] = useState<Record<string, ModelInfo[]>>({});
  const asked = useRef(new Map<string, string>());
  const generation = useRef(0);
  const used = [...new Set(inUse)].sort().join();
  useEffect(() => {
    const epoch = ++generation.current;
    const signature = (id: string) => {
      const status = statuses.find(one => one.id === id);
      return JSON.stringify([refresh, status?.location, status?.address, status?.installed, status?.hasKey, status?.version]);
    };
    const have = [...asked.current].filter(([id, key]) => key === signature(id)).map(([id]) => id);
    for (const id of catalogsToFetch(statuses, have, inUse)) {
      const key = signature(id);
      api.providerCatalog(id).then(
        (found) => {
          if (epoch !== generation.current) return;
          asked.current.set(id, key);
          setLists(all => ({ ...all, [id]: found }));
        },
        () => {
          if (epoch !== generation.current) return;
          asked.current.delete(id);
          setLists(all => (all[id] ? all : { ...all, [id]: [] }));
        },
      );
    }
    // `inUse` is a new list each time; what it holds is in `used`.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [statuses, used, refresh]);
  return lists;
}
