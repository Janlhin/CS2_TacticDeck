/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/video/sequences/build-players-options.ts
 * 已剥离：无（仅保留本地类型互引）
 */
import type { SequencePlayerOptions } from '../types/sequence-player-options.ts';
import type { MatchPlayer } from '../types/match-player.ts';

type Options = {
  players: MatchPlayer[];
  // Players whose kills must be highlighted in death notices.
  highlightedSteamIds: string[];
  // Players whose voices must be heard. When undefined, it falls back to the "player voices" setting.
  voiceSteamIds: string[] | undefined;
  playerVoicesEnabled: boolean;
};

function getVoiceSteamIds({
  players,
  voiceSteamIds,
  playerVoicesEnabled,
}: Pick<Options, 'players' | 'voiceSteamIds' | 'playerVoicesEnabled'>) {
  if (voiceSteamIds !== undefined) {
    return voiceSteamIds;
  }

  return playerVoicesEnabled ? players.map((player) => player.steamId) : [];
}

export function buildPlayersOptions({ players, highlightedSteamIds, voiceSteamIds, playerVoicesEnabled }: Options) {
  const enabledVoiceSteamIds = getVoiceSteamIds({ players, voiceSteamIds, playerVoicesEnabled });
  const options: SequencePlayerOptions[] = players.map((player) => {
    return {
      steamId: player.steamId,
      playerName: player.name,
      showKill: true,
      highlightKill: highlightedSteamIds.includes(player.steamId),
      isVoiceEnabled: enabledVoiceSteamIds.includes(player.steamId),
    };
  });

  return options;
}
