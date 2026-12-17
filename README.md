![Delights Boys](dlby.jpg)

# Delights Boys

En el Delights Cabaret de Port Gellhorn bailan 33 chicos. Mod para GTA VI 1.0.2.1 con Vodka.

[English](#english)

- Todos son adultos, de cuerpo marcado y con nombre artístico.
- Tanga rosa o amarilla, cadenas, relojes y anteojos.
- Hacen lo mismo que las bailarinas: caminan por el salón, bailan en los caños, saludan y dan el baile privado.
- Los colores, la altura y la lista de chicos se cambian en un archivo de texto.

## Instalar

1. [**Descargá Delights Boys 1.0.0**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0.zip). El ZIP incluye el mod y las voces.
2. En el launcher de Vodka, abrí **Mods → Open folder**.
3. Con el juego cerrado, extraé `delights-boys.dll` y `delights-boys-voces.bin` en esa carpeta. Si ya tenías el mod, conservá tu `delights-boys.ini`.
4. Abrí el juego.

Probado con Vodka v0.7.1 y v0.7.5. Podés desactivarlo desde **Mods**.

## Configurar

La primera vez que abrís el juego aparece `delights-boys.ini` al lado del .dll. Se abre con el Bloc de notas y adentro está explicado qué es cada cosa. Para sacar a un chico, borrá su línea. Los cambios se aplican al abrir el juego de nuevo.

## Si algo no anda

- Si seguís oyendo las voces del juego, verificá que el archivo se llame `delights-boys-voces.bin`, que esté junto a la DLL y que en `[opciones]` del `.ini` figure `voz = 2924721d`.
- Al entrar al club, alguno puede tardar unos segundos en quedar en tanga: el juego todavía está cargando su ropa.
- Para avisar de un problema, abrí un [issue](https://github.com/hotxulo/delights-boys/issues) y adjuntá `delights-boys.log`, que está al lado del .dll.

## Compilar

Con Rust (probado con la 1.100):

```
cargo build --release --target x86_64-pc-windows-msvc
```

Queda en `target\x86_64-pc-windows-msvc\release\delights_boys.dll`.

## English

This mod brings 33 male dancers to Delights Cabaret in Port Gellhorn. Requires GTA VI 1.0.2.1 and Vodka.

- All dancers are adults with athletic builds and stage names.
- Pink or yellow thong, chains, watches and glasses.
- They do everything the original dancers do: walk the floor, work the poles, greet you and give private dances.
- Colours, height and the list of guys can be changed in a text file.

### Install

1. [**Download Delights Boys 1.0.0**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0.zip). The ZIP includes the mod and the voices.
2. In the Vodka launcher, open **Mods → Open folder**.
3. With the game closed, extract `delights-boys.dll` and `delights-boys-voces.bin` into that folder. If you're updating, keep your existing `delights-boys.ini`.
4. Start the game.

Tested with Vodka v0.7.1 and v0.7.5. You can disable the mod in **Mods**.

### Settings

`delights-boys.ini` appears next to the DLL the first time you start the game, with comments in English. Restart the game after changing it.

### Troubleshooting

- If you still hear the original voices, check that `delights-boys-voces.bin` is next to the DLL and that `[opciones]` in the `.ini` contains `voz = 2924721d`.
- When you walk in, some guys may take a few seconds to lose their street clothes while the game loads their outfits.
- To report a problem, open an [issue](https://github.com/hotxulo/delights-boys/issues) and attach `delights-boys.log`, which is next to the DLL.

## Licencia / License

[GPL-3.0-or-later](LICENSE).

Mod hecho por fans, gratis y sin fines de lucro. El mod no modifica los archivos del juego en disco ni sirve para conseguirlo. No tiene relación con Rockstar Games ni Take-Two, ni su aprobación. Grand Theft Auto es una marca de Take-Two.

Free, non-commercial fan mod. The mod doesn't change game files on disk or help anyone obtain the game. Not affiliated with or endorsed by Rockstar Games or Take-Two. Grand Theft Auto is a trademark of Take-Two.
