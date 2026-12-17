![Delights Boys](cartel.jpg)

# Delights Boys

Mod de GTA VI: en el Delights Cabaret de Port Gellhorn bailan chicos.

[English](#english)

- 33 chicos distintos, todos adultos y de cuerpo marcado.
- Tanga rosa o amarilla, cadenas, relojes y anteojos.
- Hacen lo mismo que las bailarinas: caminan por el salón, bailan en los caños, saludan y dan el baile privado.
- Tienen nombre artístico de varón y una voz masculina opcional.
- Los colores, la altura y la lista de chicos se cambian en un archivo de texto.

## Instalar

1. Bajá el [**ZIP con la voz masculina**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0-con-voz.zip).
2. En el launcher de Vodka, abrí **Mods → Open folder**.
3. Extraé `delights-boys.dll` y `delights-boys-voces.bin` juntos en esa carpeta y abrí el juego.

**¿Ya tenés la DLL?** Bajá solo [**delights-boys-voces.bin**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-voces.bin), ponelo al lado de la DLL y reiniciá el juego. Conservá tu `.ini`.

Si preferís las voces del juego, instalá solo [**delights-boys.dll**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys.dll) o sacá el `.bin` y reiniciá. Para desactivar todo el mod, apagalo en **Mods**.

Está probado con Vodka v0.7.1 y v0.7.5. Solo funciona con la versión 1.0.2.1 del juego.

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

GTA VI mod: the dancers at the Delights Cabaret in Port Gellhorn are guys.

- 33 different guys, all adults, all ripped.
- Pink or yellow thong, chains, watches and glasses.
- They do everything the original dancers do: walk the floor, work the poles, greet you and give private dances.
- Male stage names and an optional male voice.
- Colours, height and the list of guys can be changed in a text file.

### Install

1. Download the [**ZIP with the male voice**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-1.0.0-con-voz.zip).
2. In the Vodka launcher, open **Mods → Open folder**.
3. Extract `delights-boys.dll` and `delights-boys-voces.bin` into that folder together and start the game.

**Already have the DLL?** Download just [**delights-boys-voces.bin**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys-voces.bin), put it next to the DLL and restart the game. Keep your existing `.ini`.

For the original voices, install just [**delights-boys.dll**](https://github.com/hotxulo/delights-boys/releases/download/v1.0.0/delights-boys.dll) or remove the `.bin` and restart. You can disable the entire mod in **Mods**.

Tested with Vodka v0.7.1 and v0.7.5. Requires game version 1.0.2.1.

### Settings

`delights-boys.ini` appears next to the DLL the first time you start the game, with comments in English. Restart the game after changing it.

### Troubleshooting

- If you still hear the original voices, check that `delights-boys-voces.bin` is next to the DLL and that `[opciones]` in the `.ini` contains `voz = 2924721d`.
- When you walk in, some guys may take a few seconds to lose their street clothes while the game loads their outfits.
- To report a problem, open an [issue](https://github.com/hotxulo/delights-boys/issues) and attach `delights-boys.log`, which is next to the DLL.

## Licencia / License

[GPL-3.0-or-later](LICENSE).

Mod hecho por fans, gratis y sin fines de lucro. El paquete opcional usa una conversión de las voces del juego con Applio. El mod no modifica los archivos del juego en disco ni sirve para conseguirlo. No tiene relación con Rockstar Games ni Take-Two, ni su aprobación. Grand Theft Auto es una marca de Take-Two.

Free, non-commercial fan mod. The optional pack uses in-game dialogue converted with Applio. The mod doesn't change game files on disk or help anyone obtain the game. Not affiliated with or endorsed by Rockstar Games or Take-Two. Grand Theft Auto is a trademark of Take-Two.
