// Which members of a team can work now (T-144), for the Roster and the new-chat panel. Asks the
// core again when a member's provider or model changes. The others keep their last answer
// meanwhile, so rows don't flicker; a changed one shows as being checked.
import { useEffect, useMemo, useState } from "react";
import type { AgentSpec, MemberStatus, RosterPreset } from "./api";
import { api } from "./client";

/** What an answer is about: it says nothing about another provider or model. */
const subject = (a: AgentSpec) => `${a.provider}:${a.model}`;

export function useTeamStatus(team: RosterPreset | undefined): Map<string, MemberStatus> | null {
  const [answers, setAnswers] = useState<{ team: string; of: Map<string, MemberStatus> } | null>(null);
  const id = team?.id ?? "";
  // Switching a member on or off needs no new check.
  const key = team ? JSON.stringify(team.agents.map((a) => [a.id, subject(a)])) : "";
  useEffect(() => {
    if (!team) return;
    let alive = true;
    const asked = new Map(team.agents.map((a) => [a.id, subject(a)]));
    api
      .checkTeam(team)
      .then(
        (list) =>
          alive &&
          setAnswers({ team: team.id, of: new Map(list.map((s) => [`${s.agentId} ${asked.get(s.agentId)}`, s])) }),
      )
      .catch(() => {});
    return () => void (alive = false);
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `key` stands for the team
  }, [id, key]);
  return useMemo(() => {
    if (!team || answers?.team !== id) return null;
    const known = new Map<string, MemberStatus>();
    for (const a of team.agents) {
      const s = answers.of.get(`${a.id} ${subject(a)}`);
      if (s) known.set(a.id, s);
    }
    return known;
    // eslint-disable-next-line react-hooks/exhaustive-deps -- `key` stands for the team
  }, [answers, id, key]);
}
