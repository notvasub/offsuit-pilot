# Troubleshooting

Start with `offsuit-pilot doctor`. It checks each part and says what to do.

| What you see | What to do |
| --- | --- |
| No iPhone found | Use a cable that carries data, not only power. Unlock the phone. |
| This computer is not trusted | Unlock the phone, run `offsuit-pilot setup`, and tap **Trust** on the phone. |
| Developer Mode is off | On the phone: **Settings > Privacy & Security > Developer Mode**. It restarts, and then asks once more. |
| The switch for Developer Mode is not there | Run `offsuit-pilot setup` with the phone connected: that makes it appear. |
| The developer services are missing | The phone forgets the developer image when it restarts. `play` loads it again; the phone must be unlocked and the computer online. |
| Offsuit shows no labels | This happens sometimes. Close Offsuit completely and open it again. You lose your seat, not your balance. |
| The screen cannot be read | The phone is locked, or iPhone Mirroring is on. Mirroring blocks accessibility, so close it. |
| Only that size is supported | See [Other iPhones](../README.md#other-iphones). |
| I lost track of the betting | It checks or folds for the rest of that hand, and starts fresh with the next one. |
| The poker engine stopped at once | Look in `~/.offsuit-pilot/logs/engine.log`. |

## Where things are

Everything is in `~/.offsuit-pilot`: the model, the engine, its own copy of Rust, and a log of every run in `runs/`. The launcher is in `~/Applications`. `offsuit-pilot uninstall` deletes all of it.
