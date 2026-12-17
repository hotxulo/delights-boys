![Delights Boys](dlby.jpg)

# Delights Boys

**GTA VI 1.0.2.1 · Vodka** · [English](#english)

Los pibes se pasean por el salón, te saludan y bailan en el caño. Si te pinta, también podés pedir un baile privado.

Usan tangas rosas o amarillas y las combinan con cadenas, relojes y anteojos. Vos elegís quiénes aparecen y qué accesorios lleva cada uno.

## Cómo instalarlo

1. [**Bajá Delights Boys 1.0.0**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0.zip). El ZIP ya trae las voces.
2. Cerrá el juego y, en el launcher de Vodka, entrá en **Mods → Open folder**.
3. Extraé `delights-boys.dll` y `delights-boys-voces.bin` en esa carpeta. Si ya tenías el mod, quedate con tu `delights-boys.ini`.
4. Abrí el juego y listo.

Probado con Vodka v0.7.1 y v0.7.5. Lo podés desactivar desde **Mods**.

## Dejalo a tu gusto

La primera vez que abrís el juego, el mod crea `delights-boys.ini` al lado de la DLL. Abrilo con el Bloc de notas.

- En `[opciones]` podés cambiar el color de las tangas y la altura mínima.
- En `[chicos]` elegís los accesorios de cada pibe. Si querés sacar a alguno, poné `;` al principio de su línea. Conviene dejar a los tres primeros para que el juego cargue las tangas.

Guardá los cambios y volvé a abrir el juego para que los tome.

## Si algo no anda

- **¿Seguís escuchando las voces originales?** Fijate que `delights-boys-voces.bin` esté al lado de la DLL y que en `[opciones]` del `.ini` diga `voz = 2924721d`.
- **¿Alguno sigue con ropa de calle cuando entrás al club?** Dale unos segundos. El juego todavía está cargando el vestuario.
- **¿Te sigue dando problemas?** [Abrí un issue](https://github.com/hotxulo/delights-boys/issues) y adjuntá `delights-boys.log`. Lo encontrás al lado de la DLL.

## Cómo compilarlo

Si querés compilarlo por tu cuenta, corré este comando desde la carpeta del proyecto. Está probado con Rust 1.100.

```sh
cargo build --release --target x86_64-pc-windows-msvc
```

La DLL queda en `target\x86_64-pc-windows-msvc\release\delights_boys.dll`.

## English

**Requires GTA VI 1.0.2.1 and Vodka.**

The guys walk the floor, greet you and dance on the poles. You can also ask for a private dance.

They wear pink or yellow thongs, chains, watches and glasses. You choose who appears and which accessories each dancer wears.

### Install

1. [**Download Delights Boys 1.0.0**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0.zip). The ZIP includes the mod and the voices.
2. In the Vodka launcher, open **Mods → Open folder**.
3. With the game closed, extract `delights-boys.dll` and `delights-boys-voces.bin` into that folder. If you're updating, keep your existing `delights-boys.ini`.
4. Start the game.

Tested with Vodka v0.7.1 and v0.7.5. You can disable the mod in **Mods**.

### Settings

The mod creates `delights-boys.ini` next to the DLL the first time you start the game. Open it in Notepad.

- Under `[opciones]`, you can change the thong colours and minimum height.
- Under `[chicos]`, you can change each dancer's accessories. To remove a dancer, put `;` at the start of his line. Keep the first three entries so the game can load the thongs.

Save your changes and restart the game.

### Troubleshooting

- If you still hear the original voices, check that `delights-boys-voces.bin` is next to the DLL and that `[opciones]` in the `.ini` contains `voz = 2924721d`.
- When you walk in, some guys may take a few seconds to lose their street clothes while the game loads their outfits.
- To report a problem, open an [issue](https://github.com/hotxulo/delights-boys/issues) and attach `delights-boys.log`, which is next to the DLL.

## Licencia / License

[GPL-3.0-or-later](LICENSE).

Mod gratuito hecho por fans y sin fines de lucro. No toca los archivos del juego en disco ni sirve para conseguirlo. No tiene relación con Rockstar Games ni con Take-Two, y ninguna de las dos empresas lo avala. Grand Theft Auto es una marca de Take-Two.

Free, non-commercial fan mod. The mod doesn't change game files on disk or help anyone obtain the game. Not affiliated with or endorsed by Rockstar Games or Take-Two. Grand Theft Auto is a trademark of Take-Two.
