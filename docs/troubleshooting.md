# Troubleshooting

Start with `offsuit-pilot doctor`. It checks each part and says what to do.

| What you see | What to do |
| --- | --- |
| No iPhone found | Use a cable that carries data, not only power. Unlock the phone. |
| This computer is not trusted | Unlock the phone, run `offsuit-pilot setup`, and tap **Trust** on the phone. |
| Developer Mode is off | On the phone: **Settings > Privacy & Security > Developer Mode**. It restarts, and then asks once more. |
| The switch for Developer Mode is not there | Run `offsuit-pilot setup` with the phone connected: that makes it appear. |
| The developer services are missing | The developer image is not loaded, for example after an iOS update. `play` loads it again; the phone must be unlocked and the computer online. |
| Offsuit shows no labels | This happens sometimes. Close Offsuit completely and open it again. You lose your seat. |
| The screen cannot be read | The phone is locked, or iPhone Mirroring is on. Mirroring blocks accessibility, so close it. |
| Only that size is supported | See [Other iPhones](../README.md#other-iphones). |
| I lost track of the betting | It checks or folds for the rest of that hand, and starts fresh with the next one. |
| This hand is not filmed: the phone is recording already | An earlier run was ended by force while it was filming. The next run with `--record` ends that recording. If that fails, restart the phone, or wait: the phone drops it after two hours. |
| The poker engine stopped at once | Look in `~/.offsuit-pilot/logs/engine.log`. |

## Where things are

Everything is in `~/.offsuit-pilot`: the model, the engine, its own copy of Rust, and a log of every run in `runs/`. The launcher is in `~/Applications`. `offsuit-pilot uninstall` deletes all of it.

## Leaving the phone as it was

1. Remove Apple's developer image, with the phone connected: `uvx pymobiledevice3 mounter umount-personalized`
2. Turn off **Settings > Privacy & Security > Developer Mode**.
3. To stop trusting this computer: **Settings > General > Transfer or Reset iPhone > Reset > Reset Location & Privacy**. This also resets those permissions for every app.
