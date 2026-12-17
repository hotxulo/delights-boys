![Delights Boys](dlby.jpg)

# Delights Boys

**GTA VI 1.0.2.1 · Vodka** · [English](#english)

Delights Boys reemplaza a las bailarinas del club por bailarines. Mantiene las animaciones originales, los saludos y los bailes privados.

## Instalación

1. [**Descargá Delights Boys 1.0.0**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0.zip).
2. Con el juego cerrado, abrí **Mods → Open folder** en el launcher de Vodka.
3. Extraé `delights-boys.dll` y `delights-boys-voces.bin` en esa carpeta.
4. Iniciá el juego.

Si ya tenías el mod, conservá tu `delights-boys.ini` para no perder los cambios.

Probado con Vodka v0.7.1 y v0.7.5. Podés desactivar el mod desde **Mods**.

## Configuración

La primera vez que iniciás el juego, el mod crea `delights-boys.ini` en la misma carpeta que la DLL. Podés editarlo con el Bloc de notas.

- En `[opciones]` elegís la altura mínima y el color de las tangas (rosa, amarillo o ambos).
- En `[chicos]` elegís qué bailarines aparecen y qué accesorios usa cada uno (cadenas, relojes o anteojos).

Para sacar a un bailarín de la lista sin borrar su configuración, agregá `;` al principio de su línea. Conviene dejar activos a los tres primeros para que el juego cargue las tangas.

Guardá el archivo y reiniciá el juego para aplicar los cambios.

## Problemas frecuentes

- Si escuchás las voces originales, revisá que `delights-boys-voces.bin` esté junto a la DLL y que en `[opciones]` figure `voz = 2924721d`.
- Al entrar al club, algunos bailarines pueden aparecer con ropa de calle durante unos segundos mientras el juego carga el vestuario.

Para reportar un problema, [abrí un issue](https://github.com/hotxulo/delights-boys/issues) y adjuntá `delights-boys.log`. Está en la misma carpeta que la DLL.

## Compilación

Ejecutá este comando desde la carpeta del proyecto. La compilación se probó con Rust 1.100.

```sh
cargo build --release --target x86_64-pc-windows-msvc
```

La DLL queda en `target\x86_64-pc-windows-msvc\release\delights_boys.dll`.

## English

**Requires GTA VI 1.0.2.1 and Vodka.**

The guys walk the floor, greet you and dance on the poles. You can also ask for a private dance.

They wear pink or yellow thongs, chains, watches and glasses. You choose who appears and which accessories each dancer wears.

### Install

1. [**Download Delights Boys 1.0.0**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0.zip).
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

Mod gratuito y sin fines de lucro, creado por fans. No modifica los archivos del juego en disco ni permite obtener el juego. No está afiliado a Rockstar Games ni a Take-Two y no cuenta con su respaldo. Grand Theft Auto es una marca de Take-Two.

Free, non-commercial fan mod. The mod doesn't change game files on disk or help anyone obtain the game. Not affiliated with or endorsed by Rockstar Games or Take-Two. Grand Theft Auto is a trademark of Take-Two.
