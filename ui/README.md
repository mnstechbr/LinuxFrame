# Inventário LinuxFrame

Aplicativo desktop em Rust com egui e eframe. A janela mostra o catálogo em português ou inglês e lê o último inventário validado pelo coletor LinuxFrame.

## Instalar

### Pacote RPM (Fedora)

```sh
version=$(sed -n 's/^Version: *//p' packaging/linuxframe.spec)
git archive --prefix=linuxframe-$version/ -o ~/rpmbuild/SOURCES/linuxframe-$version.tar.gz HEAD
rpmbuild -ba packaging/linuxframe.spec
sudo dnf install ~/rpmbuild/RPMS/x86_64/linuxframe-$version-1.*.rpm
```

O pacote instala `/usr/bin/linuxframe`, a entrada no menu, o ícone e o serviço de usuário `linuxframe-coletor` (desligado; ative com `systemctl --user enable --now linuxframe-coletor`). Ele traz o Tesseract (`tesseract-libs` e o inglês) e o `libsecret` como dependências, e recomenda o pacote de português do Tesseract. Os dados de cada pessoa continuam em `~/.local/share/linuxframe`.

### Na pasta do usuário, sem root

```sh
cargo build --release --locked
./target/release/linuxframe --install
```

O `--install` copia o programa para `~/.local/bin/linuxframe`, cria a entrada **LinuxFrame** no menu de aplicativos com o ícone e prepara `~/.local/share/linuxframe`, onde ficam o inventário (`inventory.json`) e o histórico. Tudo o que o app usa já vai dentro do binário. Para trazer dados de antes, passe `--inventory <arquivo antigo>` e `--art-dir <cache antigo de imagens>`; nada existente é substituído. O assistente de recompensas precisa do Tesseract do sistema (`sudo dnf install tesseract`). Rodar o `--install` de novo atualiza o programa.

## Executar

```sh
cargo run --release --locked -- --inventory /caminho/do/inventario.json
```

Sem `--inventory`, o app usa `~/.local/share/linuxframe/inventory.json`, que o coletor cria na primeira sincronização.

Com `--inventory`, o aplicativo roda o coletor em segundo plano: a cada sincronização do jogo (fim de missão, relé, compra) ele grava o snapshot nesse arquivo e atualiza a grade, as moedas do topo e o horário no rodapé. Também recarrega o snapshot quando outro processo altera o arquivo. Também aceita `--section relics`, `--filter missing` e um caminho opcional `--art-dir` para o cache das miniaturas.

Fechar a janela deixa o app na bandeja do sistema (o assistente de recompensas continua ativo). O ícone abre a janela de novo ou fecha de vez; abrir o LinuxFrame pelo menu enquanto ele está na bandeja traz a mesma janela. Sem bandeja na área de trabalho, fechar encerra o app.

O status de posse usa os IDs do jogo e a cobertura registrada no snapshot. As relíquias do mesmo nome aparecem juntas e suas quantidades somam os refinamentos. Itens da conta sem correspondência no catálogo continuam pesquisáveis pelo ID.

O catálogo e as miniaturas públicas vêm de [WFCD Warframe Items](https://github.com/WFCD/warframe-items). O app traz uma cópia do catálogo e, uma vez por dia, pergunta à API do WFCD se há uma mais nova (com ETag, então sem download quando nada mudou). A versão nova fica no banco local (tabela `documents`) e passa a valer na hora, então itens de atualizações do jogo aparecem sem instalar outra versão do LinuxFrame. O snapshot da conta é lido localmente. As miniaturas são buscadas sob demanda no CDN do WFCD.

## Histórico e Estatísticas

Cada sincronização fica gravada em `$XDG_DATA_HOME/linuxframe/linuxframe.sqlite` (ou `~/.local/share/linuxframe/linuxframe.sqlite`): o horário, as moedas, o último estoque e o que mudou em cada item. Sincronizações repetidas são ignoradas e uma sincronização antiga que chegue depois não volta o estoque.

Moedas contam como itens farmados: créditos, platina e Endo entram nas mudanças com o nome do saldo, e ducados pelo item PrimeBucks. Todos os grupos de inventário do snapshot entram no estoque.

### Gravador em segundo plano

Para gravar cada missão mesmo com o app fechado, o modo `--record` roda sem janela: segue o jogo, reescreve o snapshot e grava a sincronização no histórico. O serviço de usuário em [`systemd/linuxframe-coletor.service`](../systemd/linuxframe-coletor.service) inicia com a sessão:

```sh
cp systemd/linuxframe-coletor.service ~/.config/systemd/user/   # usa ~/.local/bin/linuxframe
systemctl --user enable --now linuxframe-coletor
journalctl --user -u linuxframe-coletor -f
```

Uma trava (`coletor.lock`, ao lado do banco) garante que só um processo siga o jogo. Com o serviço ativo, o app só lê o arquivo e o rodapé mostra **Gravador em segundo plano**. O `--inventory` do serviço precisa ser o mesmo arquivo que o app abre.

A tela **Estatísticas** mostra as moedas ao longo das sincronizações, a coleção por categoria, as mudanças recentes e o valor estimado do estoque negociável. As cotações vêm do Warframe.market em segundo plano, uma consulta a cada 1,2 s, primeiro para os itens negociáveis da conta e depois para todos os mods (usadas também em **Ordenar por → Preço**). Cada cotação vale por 24 horas. O valor é a mediana das cinco ofertas de venda online mais baratas vezes a quantidade; mods contam como nível 0 e relíquias como intactas.

## Farm

A aba **Farm** mostra onde conseguir qualquer item: peças Prime, mods, recursos, Warframes e armas inteiros (com a melhor rota de cada parte que falta) e as moedas (créditos, platina, Endo, ducados). As fontes vêm das tabelas de drop de [drops.warframestat.us](https://drops.warframestat.us/), guardadas em `~/.cache/linuxframe/drops` e conferidas uma vez por dia pela versão. As fissuras ativas e o Baro vêm do estado do mundo oficial, a cada minuto.

Cada rota mostra a chance, as tentativas para 90%, o tempo esperado por unidade (ou a quantidade por hora) e o que cai junto na mesma missão. Para relíquias, mostra as que você tem, onde farmar a relíquia, se ela está no cofre e as fissuras do tier abertas agora. Boosters e habilidades de loot aparecem só em drops de inimigos e recursos. A Platina lista as relíquias que mais rendem por hora, as suas relíquias que mais valem abrir e os itens valiosos que caem direto em missões, com as cotações do Warframe.market. Os tempos de missão são estimativas descritas em [ROTAS.md](../ROTAS.md).

## Assistente de recompensas

Com o LinuxFrame aberto (pode estar minimizado), a escolha de recompensa da fissura ganha uma faixa sob as cartas, com platina, ducados, posse e conjunto de cada carta. Pelo EE.log do Warframe o app sabe quando a missão é de fissura; só nela confere o título da tela algumas vezes por segundo e, quando a escolha abre, captura a janela do jogo e lê os nomes com o Tesseract (`tesseract` com o pacote `eng`; com `tesseract-langpack-por` lê melhor nomes em português). O app roda pelo X11 (XWayland) para a faixa poder ficar acima do jogo.

## Combos na tela

Com o Dante ou o Lavos equipado e o jogo em foco, um cartão pequeno mostra as teclas de cada combo e o efeito, e acompanha as teclas 1 a 4 conforme você aperta (ordem das Verses do Dante; elementos segurados do Lavos). O Warframe vem do loadout ativo no inventário ou do EE.log quando ele carrega no jogo. Tamanho e posição ficam em Configurações → Combos na tela.

## Idioma

Use **Configurações** no menu lateral para alternar entre português e inglês. Selecionar um idioma salva a preferência em `$XDG_CONFIG_HOME/linuxframe/settings.json` ou `~/.config/linuxframe/settings.json`. Também é possível usar `--language pt` ou `--language en` para uma execução. A busca aceita os nomes do item nos dois idiomas e o vínculo com o inventário usa os IDs do jogo. Textos de fontes que só oferecem dados em inglês são identificados na ficha.

## Ficha do item

Clique em um item da grade para consultar **Resumo**, **Como obter** e **Mercado**. A ficha mostra a origem do diagrama antes da fabricação e identifica os métodos especiais de obtenção de armas de adversários. Inclui dados do [catálogo WFCD](https://github.com/WFCD/warframe-items), das [tabelas de drops](https://drops.warframestat.us/) e da [tabela de diagramas da WARFRAME Wiki](https://wiki.warframe.com/w/Blueprints). A ficha também consulta a API da Wiki sob demanda para mostrar um trecho da seção de obtenção quando ela está disponível, com link para o texto completo.

O Mercado vincula anúncios pelo identificador do jogo. Consulta ofertas online dos itens comuns na API v2 do Warframe.market e ofertas de compra direta de Liches Kuva e Irmãs de Parvos na API de contratos v1. Ambas usam PC com crossplay e cache de três minutos. Os contratos também exibem o bônus, o elemento, a presença de efêmera e a disponibilidade do vendedor.

### Atualizar os dados incorporados

Baixe o catálogo WFCD em português (`Accept-Language: pt`) com os campos `uniqueName,name,description,drops,components,buildPrice,buildTime,wikiaUrl,rewards` de `https://api.warframestat.us/items`. Baixe também o mesmo catálogo em inglês (`Accept-Language: en`) com `uniqueName,name,description` para a correspondência com os nomes nas tabelas.

Use `https://api.warframe.market/v2/items`, `/v2/lich/weapons` e `/v2/sister/weapons` com `Language: pt` e um `User-Agent` que identifique o LinuxFrame. Para drops e diagramas, use `https://drops.warframestat.us/data/all.slim.json` e o HTML de `https://wiki.warframe.com/w/Blueprints`.

```sh
cargo run --release --locked --example pack_profile -- wfcd-items.json wfm-items.json all.slim.json wfcd-en.json wiki-blueprints.html lich.json sister.json assets/profile.json.gz
cargo build --release --locked
```

### Cartas de Mods e fontes de obtenção

O índice `assets/guide-sources.json` reúne miniaturas de cartas, efeitos em português do Public Export e relações entre inimigos e missões da Wiki. As sugestões baseadas em cenário e facção aparecem separadas dos nós ou modos listados para o inimigo. As imagens aparecem ao passar o mouse e são guardadas no cache local.

Para gerar o índice, baixe o JSON de [Mods do WFCD](https://api.warframestat.us/mods?language=pt) como `pt-wfcd-mods.json`, os arquivos `ExportUpgrades_pt` e `ExportRegions_pt` indicados no [índice do Public Export](https://content.warframe.com/PublicExport/index_pt.txt.lzma) como `upgrades-pt.json` e `regions-pt.json`, e o código-fonte público de [Missões](https://wiki.warframe.com/w/Module:Missions/data?action=raw) e das [partições de Inimigos](https://wiki.warframe.com/w/Module:Enemies/data) como `missions.lua` e `enemy-<facção>.lua` no mesmo diretório. Gere antes o `assets/profile.json.gz`: os nós que só aparecem nas tabelas de drops, como Hapke e Arcadia, entram no índice a partir dele.

```sh
cargo run --release --locked --example pack_guides -- /caminho/das/fontes assets/guide-sources.json assets/profile.json.gz
```

Em português, a moldura, o dreno, a polaridade e a barra vêm da carta da Wiki. A arte limpa do jogo (`textureLocation` do `ExportManifest`) é desenhada por cima, no lugar exato onde a Wiki a colocou, e o nome, os efeitos e o tipo em português ficam sobre a arte escurecida, na cor de texto da própria carta. Para calcular esse encaixe, ponha no diretório das fontes o `ExportManifest.json`, as cartas da Wiki em `wiki-cards/` e as texturas em `export-art/` (o caminho da textura com `/` trocado por `__`). O `pack_guides` grava o resultado de cada carta em `art-fits.csv`.

O número de dreno do selo é redesenhado com o custo do nível escolhido (dreno base + nível), sobre a cor da própria placa; a imagem da Wiki mostra o custo no nível máximo e às vezes de uma versão antiga ou da variante normal, que a Flawed compartilha. Auras mantêm o número original.

Sem arte limpa, o app cobre o texto em inglês detectado na carta. Modelos diferentes (Railjack, Parazon, Riven, Tomo, Amálgama) aparecem como na Wiki.

Para conferir todas as cartas, `audit_cards` desenha cada uma como o app, sem o texto, em folhas de contato:

```sh
cargo run --release --locked --example audit_cards -- assets/guide-sources.json /caminho/das/fontes /tmp/auditoria
```

## Mercado

A aba **Mercado** conecta a conta do [warframe.market](https://warframe.market/). Para entrar, use o e-mail e a senha do site. O warframe.market ainda não abre o OAuth para outros apps, então o LinuxFrame usa o login v1, o mesmo do WFInfo. A senha vai direto para o site e não é guardada. O app guarda só a chave de acesso (JWT), no chaveiro do sistema, pelo `secret-tool` (libsecret). **Sair** apaga a chave.

Com a conta conectada:

- **Minhas ofertas** lista as ofertas de venda e compra. Cada uma permite mudar preço, quantidade e visibilidade, marcar **Vendi 1** (fecha uma unidade como negociada) ou excluir com dois cliques.
- **Anunciar do inventário** lista os itens negociáveis da conta, dos mais valiosos, com o preço sugerido pela mediana das 5 ofertas de venda mais baratas. **Anunciar** abre preço e quantidade e **Publicar** cria a oferta visível. Mods saem no nível 0. Relíquias aparecem uma linha por refinamento que você tem (Intacta, Radiante…) e são anunciadas nesse refinamento; esculturas Ayatan ficam para o site, que pede as estrelas encaixadas. **Vendi N** registra a venda de um lote inteiro.

O catálogo do site (nomes em português e inglês e o ID do jogo de cada item) fica em `~/.cache/linuxframe/warframe-market-items.json`. Ele só é baixado de novo quando a versão publicada em `/v2/versions` muda. As consultas da conta saem uma por vez, com 0,4 s entre elas, abaixo do limite de 3 por segundo do site. Nada é automático: cada mudança numa oferta é um clique de quem usa.

## Diagnóstico local

Para investigar um problema que aparece e some, crie a pasta `~/.local/share/linuxframe/diagnostico`. Enquanto ela existir, o app grava em `eventos.jsonl` o tempo de cada leitura do assistente, a posição das cartas na faixa, quadros lentos, erros, pânicos e um resumo de memória por minuto, e guarda em `capturas/` a tela de recompensas antes e depois da faixa (as 400 mais recentes). Nada sai do computador. Apague a pasta para desligar.

## Relatos e apoio

No pé do menu lateral, **Encontrou um problema?** abre uma janela para descrever o que aconteceu. O botão **Abrir no GitHub** abre a página de nova issue de [mnstechbr/LinuxFrame](https://github.com/mnstechbr/LinuxFrame) já preenchida com a descrição, a versão do app, o sistema, a tela e o erro exibido; a pessoa revisa e envia com a própria conta, e o app não guarda nenhum token. **Apoie o projeto** abre a página do GitHub Sponsors.

## Licença

O código do LinuxFrame é software livre sob a [GPL-3.0 ou posterior](../LICENSE): pode ser usado, estudado, modificado e redistribuído, desde que as versões distribuídas continuem com o código aberto sob a mesma licença.

A arte do jogo não faz parte dessa licença. Os ícones de platina e ducado (`ui/assets/recompensas/platina.png` e `ducado.png`), as miniaturas de itens e os nomes do Warframe pertencem à Digital Extremes e são usados como conteúdo de fã, sem afiliação com a empresa. Os cenários de `ui/assets/recompensas` e o fundo do app foram gerados para o projeto.
