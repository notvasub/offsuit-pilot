# Troubleshooting

Start with `offsuit-pilot doctor`. It checks each part and says what to do.

| What you see | What to do |
| --- | --- |
| No iPhone found | Use a cable that carries data, not only power. Unlock the phone. |
| This computer is not trusted | Unlock the phone, run `offsuit-pilot setup`, and tap **Trust** on the phone. |
| Developer Mode is off | On the phone: **Settings > Privacy & Security > Developer Mode**. It restarts, and then asks once more. |
| The switch for Developer Mode is not there | Run `offsuit-pilot setup` with the phone connected: that makes it appear. |
| Apple's developer image is not loaded | It is gone after an iOS update, for example. Run `offsuit-pilot setup`; the phone must be unlocked and the computer online. |
| Offsuit gives no labels any more | This happens sometimes, even in the middle of a hand. Only restarting Offsuit helps, and the next game offers to do that. If you have a seat, leave the table by hand first: then your chips go back to your balance. |
| The screen cannot be read | The phone is locked, or iPhone Mirroring is on. Mirroring blocks accessibility, so close it. |
| Another screen size | See [Other iPhones](../README.md#other-iphones). |
| I lost track of the betting | It checks or folds for the rest of that hand, and starts fresh with the next one. |
| This hand is not filmed: the phone is recording already | An earlier game was ended by force while it was filming. The next game with videos ends that recording. If that fails, restart the phone, or wait: the phone drops it after two hours. |
| Playing without Jev | There is no OpenCode key. Sign in to OpenCode, set `OPENCODE_API_KEY`, or give the setting `key-command` a command that prints the key. |
| An improvement made things worse | `offsuit-pilot rollback` |

## Where things are

Everything is in `~/.offsuit-pilot`: the settings in `config.json`, the model, the version before the last improvement, and a log of every game in `runs/`. The program itself is `~/.local/bin/offsuit-pilot`, and the launcher is in `~/Applications`. `offsuit-pilot uninstall` deletes everything except the program itself.

## Leaving the phone as it was

1. Remove Apple's developer image, with the phone connected. This program cannot do it yet, but another one can: `uvx pymobiledevice3 mounter umount-personalized`
2. Turn off **Settings > Privacy & Security > Developer Mode**.
3. To stop trusting this computer: **Settings > General > Transfer or Reset iPhone > Reset > Reset Location & Privacy**. This also resets those permissions for every app.
