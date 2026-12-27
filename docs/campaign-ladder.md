# Campaign leaderboard and Bridge Stories

In the desktop client, **Leaderboard** is locked while logged out. Log in from the title screen's top-right **Log in** button (which stores a 30-day sliding session in the OS credential store) to unlock **Leaderboard**, browse Campaign standings, and jump directly to **Around me**. You can search by part of a display name or by a full handle such as `Stormcrow#004821`. Choose a player to open their recent matches. If your session expires (`401`) while viewing standings or match details, the client clears the expired session and returns to the title screen so you can log in again.

After a rated Campaign match, the results screen shows the published score change and the beginning of the Bridge Story. **View standings** opens the complete match record (while signed in). If the matchmaker is still saving the result, the game retries until it can show the result or the reservation ends.

The matchmaker also serves `/standings` over HTTP without logging in. Change the season to browse past standings. Player links use public tags and still work after a rename. Match links use the matchmaker UUID and work after reconnecting.

Seasons follow calendar quarters in UTC. A player earns a public rank after ten completed rated matches in a season. The seasonal score uses a separate Weng–Lin rating. Matchmaking MMR stays private, and bridge activity does not change the score. A match that finishes after the season boundary still counts toward the season it was assigned.

Bridge Stories report each opening, the first completed crossing by each team, and side-lane towers that fell while the bridge was open. A hero already crossing when the bridge closes can finish. Older results can still be opened even if the room did not publish bridge events.
