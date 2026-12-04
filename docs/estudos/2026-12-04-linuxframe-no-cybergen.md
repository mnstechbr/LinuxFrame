# LinuxFrame no CyberGen

Estudo de 2026-12-04, refeito no mesmo dia. Para este estudo abri o site no ar (cybergen.mnstech.com.br) página por página e li o código em `~/Projetos/CyberGen`.

## O que o CyberGen é hoje

O site já foi pensado para vários jogos. Hoje só um está aberto, o ROB RUN. O que existe hoje:

| Parte | No ar | Por jogo? |
|---|---|---|
| **Wiki** (`/wiki`) | Escolha do jogo: cartão do ROB RUN, "Próximo jogo" e "Sugira um jogo". A wiki do ROB RUN tem 458 itens com preço, raridade e filtros, além das abas Remessas, Coleções, Produção, Cargas, Golpes, Regras e Guias. | Sim |
| **Mapa** (`/mapa`) | Mesma escolha de jogo. O ROB RUN tem bairros e prédios, com o que aparece em cada um. | Sim |
| **Meu painel** (`/painel`) | "Seu inventário", lido pelo app de captura, mais partidas, guilda e lucro (este com números de exemplo). | Hoje só ROB RUN |
| **Guilda** | Membros, reserva de farm, pings no mapa e alerta de raid no Discord. | Feita para o jeito do ROB RUN |
| **Baixar** (`/baixar`) | Um app só, o leitor do ROB RUN (Tauri 0.3.0 para Windows, AppImage, RPM e DEB). | Não, é um app só |
| **Início** | Seção "Jogos atendidos" com ROB RUN e "Próximo jogo". | Sim |

No código, a lista de jogos fica em `src/data/games/index.ts` (`GAMES`), e o próprio arquivo explica como colocar um jogo novo:

1. Criar uma pasta `src/data/games/<slug>/` com os dados.
2. Adicionar uma entrada em `GAMES` (nome, arte, linha da wiki, linha do mapa, `load`).
3. Criar as telas em `src/pages/wiki/<slug>/` (e `src/pages/mapa/<slug>/`, se tiver mapa).

Então o "hub" já tem um formato: **cada jogo ganha wiki, mapa, painel e um app que lê o jogo**. Não é uma loja de extensões soltas.

## Onde o LinuxFrame entra

O Warframe pode ser o "Próximo jogo". O LinuxFrame já tem quase tudo o que o CyberGen pede de um jogo:

| O CyberGen pede | O LinuxFrame já tem |
|---|---|
| Wiki com itens, preço e onde conseguir | Catálogo completo com nomes em português e imagens (WFCD), preços do warframe.market, tabelas de drop, relíquias e o que cada uma dá |
| Mapa | Rotas de farm e chance por missão (`routes.rs`, `farm.rs`). O equivalente no Warframe é o mapa estelar |
| App que lê o jogo | O próprio LinuxFrame, que lê o inventário, as recompensas, o EE.log e as trocas |
| Painel do jogador | O app já mostra inventário, histórico e mercado, mas só no computador |
| Baixar | RPM nas releases do GitHub |

## Proposta em etapas

### Etapa 1: Warframe na wiki e no download (sem mexer em conta)

- Entrada `warframe` em `GAMES`, com arte própria. Não usar arte oficial sem permissão.
- `src/data/games/warframe/`: o LinuxFrame exporta um JSON com itens, relíquias e drops, que vai para o site na hora de publicar. Os preços podem vir do warframe.market no navegador ou de um JSON gerado junto.
- Telas da wiki, `/wiki/warframe` com as abas:
  - **Itens**: preço em platina e onde dropa.
  - **Relíquias**: o que dá e quanto vale abrir.
  - **Farm**: as melhores missões para cada item.
- Download: a página `/baixar` passa a ter uma escolha por jogo. A do Warframe leva ao LinuxFrame, avisando que é **só para Linux**.

O app do LinuxFrame não muda nada.

### Etapa 2: mapa do Warframe

`/mapa/warframe` com o mapa estelar: planetas e missões, o que cada missão dá e a chance. Os dados já estão no LinuxFrame. O trabalho é a tela.

### Etapa 3: painel e guilda (depende de decisão)

- O LinuxFrame se conectaria à conta do CyberGen do mesmo jeito que o leitor do ROB RUN: entrar pelo Discord e autorizar o app.
- Ele mandaria o inventário para "Seu inventário". Para o clã, faria grupos de relíquia e um aviso de fenda.
- Isso quebra a regra de hoje do LinuxFrame, em que tudo fica no computador. Teria de ser opcional, e o servidor passaria a guardar dados do Warframe.

## Cuidados

- **Aviso de direitos:** o rodapé atual diz que a arte do ROB RUN aparece "com permissão" da Kefir. Para o Warframe não temos essa permissão. O texto precisa ser outro: ferramenta de fã, sem ligação com a Digital Extremes, seguindo a política de conteúdo de fã deles. Também é preciso citar o WFCD e o warframe.market como fontes.
- **O CyberGen é para guildas:** o Warframe entra bem pela wiki e pelo farm. A parte de guilda do ROB RUN (reserva de banco, alerta de raid) não serve para o Warframe.
- **O app só existe para Linux:** quem joga Warframe no Windows vai poder usar a wiki e o mapa, mas não o app. Deixar isso claro no cartão do jogo.

## Recomendação

Começar pela **etapa 1**. Ela usa o caminho que o CyberGen já previu para jogo novo, aproveita os dados prontos do LinuxFrame e não cria servidor nem conta nova. A etapa 3 só vale a pena se o Warframe atrair gente no site.
