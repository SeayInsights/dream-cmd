import { useCallback, useEffect, useRef, useState } from "react";
import type { DreamCommandClient, TimelineQuery, TimelineRecord, TimelineSource } from "../../api/types";

export type TimelineReader = Pick<DreamCommandClient, "getTimeline">;

interface TimelineState {
  records: TimelineRecord[];
  sources: TimelineSource[];
  nextCursor: TimelineQuery["cursor"] | null;
  loading: boolean;
  loadingMore: boolean;
  error: string | null;
}

const emptyState: TimelineState = {
  records: [],
  sources: [],
  nextCursor: null,
  loading: false,
  loadingMore: false,
  error: null
};

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** A bounded read cache for the current query. Dream Studio remains the event authority. */
export function useTimelineRecords(client: TimelineReader, query: TimelineQuery | null) {
  const [state, setState] = useState<TimelineState>(emptyState);
  const generation = useRef(0);
  const nextInFlight = useRef(false);

  useEffect(() => {
    const current = ++generation.current;
    nextInFlight.current = false;
    if (!query) {
      setState(emptyState);
      return;
    }
    setState({ ...emptyState, loading: true });
    client.getTimeline(query).then(
      (page) => {
        if (generation.current !== current) return;
        setState({
          records: page.records,
          sources: page.sources,
          nextCursor: page.nextCursor,
          loading: false,
          loadingMore: false,
          error: null
        });
      },
      (error) => {
        if (generation.current !== current) return;
        setState({ ...emptyState, error: message(error) });
      }
    );
    return () => {
      if (generation.current === current) generation.current++;
    };
  }, [client, query]);

  const loadMore = useCallback(async () => {
    if (!query || !state.nextCursor || nextInFlight.current) return;
    const current = generation.current;
    const cursor = state.nextCursor;
    nextInFlight.current = true;
    setState((held) => ({ ...held, loadingMore: true, error: null }));
    try {
      const page = await client.getTimeline({ ...query, cursor });
      if (generation.current !== current) return;
      setState((held) => {
        const seen = new Set(held.records.map((record) => `${record.source}:${record.id}`));
        return {
          ...held,
          records: [
            ...held.records,
            ...page.records.filter((record) => !seen.has(`${record.source}:${record.id}`))
          ],
          sources: page.sources,
          nextCursor: page.nextCursor,
          loadingMore: false
        };
      });
    } catch (error) {
      if (generation.current === current) {
        setState((held) => ({ ...held, loadingMore: false, error: message(error) }));
      }
    } finally {
      if (generation.current === current) nextInFlight.current = false;
    }
  }, [client, query, state.nextCursor]);

  return { ...state, loadMore };
}
