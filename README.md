# LinuxFrame

Companheiro do Warframe para Linux (Steam + Proton): inventário, resumo do dia (Fundição, sindicatos, Nightwave, relíquias, Baro, rivens), rotas de farm, estatísticas, ofertas no warframe.market e o valor de cada recompensa de relíquia na tela de escolha da fissura.

*A Warframe companion for Linux (Steam + Proton): inventory, a daily summary (Foundry, syndicates, Nightwave, relics, Baro, rivens), farm routes, statistics, warframe.market orders and relic reward values on the fissure reward screen.*

## Baixar e instalar

Baixe o RPM da [última versão](https://github.com/mnstechbr/LinuxFrame/releases/latest) e instale:

```sh
sha256sum -c linuxframe-*.rpm.sha256
sudo dnf install ./linuxframe-*.rpm
```

| | |
|---|---|
| Sistema | Fedora 45, `x86_64` (glibc 2.43 ou mais nova) |
| Sessão | KDE Plasma ou outra área de trabalho com bandeja (StatusNotifierItem); o jogo roda pelo XWayland |
| Dependências | Tesseract (`tesseract-libs`, inglês; português recomendado) e `libsecret`, instaladas pelo pacote |
| Assinatura | o RPM não é assinado; confira o SHA256 publicado junto |

Fechar a janela deixa o LinuxFrame na bandeja, onde o assistente de recompensas continua acompanhando o jogo. Pelo ícone dá para abrir a janela de novo ou **Fechar de vez**.

Outras formas de instalar, compilar e o que cada tela faz estão no [guia do app](ui/README.md).

## Relatos e apoio

Encontrou um problema? Use o botão no canto do app ou abra uma [issue](https://github.com/mnstechbr/LinuxFrame/issues). Para apoiar o projeto: [GitHub Sponsors](https://github.com/sponsors/mnstechbr).

## Licença

GPL-3.0-or-later. A fonte Pixelify Sans vem sob a SIL Open Font License (`ui/assets/pixelify-OFL.txt`). Warframe é marca da Digital Extremes; este projeto não tem ligação com ela.
