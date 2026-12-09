# Estudo das Rotas de farm

Este estudo define o que as Rotas de farm do LinuxFrame podem calcular com dados verificáveis, que premissas cada cálculo exige e como as rotas acompanham as mudanças do jogo ao longo do tempo. Os números abaixo vêm da ferramenta [`ui/examples/route_study.rs`](ui/examples/route_study.rs), que lê as tabelas de drop, o estado do mundo e o cache de preços reais. As fórmulas estão em [`ui/src/routes.rs`](ui/src/routes.rs), com testes.

```sh
cargo run --release --example route_study -- all.json worldState.json regions-pt.json ~/.local/share/linuxframe/linuxframe.sqlite "Alternox Prime Stock"
```

## Escopo combinado

O jogador escolhe **qualquer item do jogo**: uma peça, um recurso (ex.: Plastídeos), uma moeda (créditos, platina, Endo, ducados) ou um conjunto inteiro (ex.: um Warframe Prime). A rota mostra o jeito mais fácil, onde se consegue mais rápido e em maior quantidade, com o que já está na conta e o que está ativo no jogo agora.

- **Conjunto completo:** junta as partes (blueprint, sistemas, chassi, neurópticos), marca as que a conta já tem e dá uma rota para cada parte que falta. Para partes no cofre, mostra Varzia e o preço de mercado, porque comprar pode sair mais barato que farmar.
- **Itens sem drop** (mercado com créditos, pesquisa do Dojo, sindicatos, missões de história, Baro) mostram o caminho e o custo. O custo, como reputação ou recursos, ganha a sua própria rota.
- **Boosters e habilidades** aparecem com ícone e o ganho calculado só onde fazem efeito:

  | Fonte | Booster de recurso e de chance de recurso | Smeeta (Charm) | Nekros, Khora, Hydroid, Atlas, Ivara (loot extra) |
  | --- | --- | --- | --- |
  | Recurso de inimigo ou caixa | Sim | Sim | Sim |
  | Mod de inimigo | Só o booster de chance de mod | Não | Sim |
  | Recompensa de rotação A/B/C, relíquia, bounty | Não | Não | Não |

- **Recursos** não têm taxa publicada por minuto. A rota começa com uma estimativa marcada como estimativa e passa a usar o que a conta realmente coletou.

### Coleta registrada

Enquanto o app está aberto, o coletor grava cada sincronização no histórico SQLite. Com o app fechado nada roda, e as missões feitas nesse tempo aparecem juntas na primeira sincronização seguinte. Cada sincronização é o fim de uma missão (ou relé, compra) e guarda a variação de todos os itens e das moedas. Isso alimenta as estatísticas e calibra as rotas: taxa real de cada recurso, duração real das missões e o que cada sessão rendeu.

## Perguntas que uma rota responde

1. **Obter um item.** Onde e como conseguir as unidades que faltam, em quanto tempo esperado e com que chance em um tempo dado.
2. **Usar minhas relíquias.** Quais relíquias da conta valem abrir agora, nas fissuras ativas, para completar conjuntos, gerar platina ou ducados.
3. **Gerar platina.** Platina por hora esperada de uma atividade, com as premissas de preço e tempo à mostra.

Cada resposta mostra a fonte de cada chance, a premissa de tempo usada e o intervalo de incerteza.

## Fontes

| Fonte | O que traz | Atualização |
| --- | --- | --- |
| [Tabelas de drop](https://drops.warframestat.us/) (`all.json`) | 435 nós (274 com rotações A/B/C), 800 relíquias com as chances de cada refinamento, mods por inimigo, Arbitragem, bounties de Cetus, Fortuna, Deimos, Zariman e Laboratório Entrati | Muda a cada atualização do jogo; `info.json` traz o hash da versão |
| Estado do mundo oficial (`https://api.warframe.com/cdn/worldState.php`) | Fissuras ativas (nó, tipo, tier de Lith a Omnia, Caminho de Aço, expiração), Tempestades do Void, Alertas, Sortie, Invasões, Baro Ki'Teer, Varzia (cofre Prime), missões de sindicato | Muda a cada minuto; fissuras expiram em até ~1 h |
| Public Export (`ExportRegions`) | Nome e planeta de cada nó (`SolNode27` → E Prime, Terra), facção, nível dos inimigos | Por atualização do jogo |
| Warframe.market | Ofertas de venda e compra por item | Cache de 24 h no SQLite local |
| Inventário (coletor) | Relíquias por refinamento, Traços do Void, peças e conjuntos que a conta tem | A cada sincronização do jogo |
| Histórico local (SQLite) | Horário de cada sincronização e o que mudou por item | A cada sincronização |

**Lacunas.**
- **Arbitragem:** não está no estado do mundo oficial.
- **Tempo das missões:** o jogo não publica a duração de cada missão.
- **Drops de inimigos:** dependem de quantos inimigos aparecem por minuto, e nenhuma fonte publica isso.
- **Multiplicadores:** boosters, Smeeta e ressonância não constam das tabelas.

Essas partes entram como premissas editáveis, nunca como dado.

## Modelos de cálculo

| Situação | Modelo | Função |
| --- | --- | --- |
| Chance de conseguir em N tentativas | 1 − (1 − p)ᴺ | `at_least_one` |
| Tentativas para X% de confiança | ⌈ln(1 − X) / ln(1 − p)⌉ | `tries_for` |
| Missões contínuas (Sobrevivência, Defesa, Interceptação, Escavação) | Recompensas em ciclo A, A, B, C; a chance por minuto é a soma das chances do ciclo dividida pela duração do ciclo | `rotation`, `expected_in_run` |
| Missões de recompensa única | Uma recompensa por missão; tempo da missão mais carregamento e extração | `per_hour` |
| Relíquias em grupo | Cada jogador abre uma relíquia e o grupo leva a melhor carta: estatística de ordem sobre as distribuições de cada relíquia | `expected_best` |
| Refino | 25, 50 e 100 Traços do Void para Excepcional, Impecável e Radiante | `REFINE_COST` |

Chances por carta de relíquia, conferidas nas 800 relíquias da tabela:

| Refino | Comum (×3) | Incomum (×2) | Rara |
| --- | --- | --- | --- |
| Intacta | 25,33% | 11% | 2% |
| Excepcional | 23,33% | 13% | 4% |
| Impecável | 20% | 17% | 6% |
| Radiante | 16,67% | 20% | 10% |

## Tempo e mudança ao longo do tempo

As rotas são recalculadas quando o mundo muda, e cada resultado mostra a idade dos dados que usou.

- **Estado do mundo:** consultado a cada minuto. Uma rota de relíquias só sugere fissuras ativas e mostra quanto tempo falta para cada uma expirar. Também mostra a chegada de Baro, o cofre de Varzia e as Tempestades do Void.
- **Tabelas de drop:** conferidas uma vez por dia pelo hash de `info.json`. Uma versão nova recalcula as rotas e marca as relíquias que entraram ou saíram do cofre.
- **Preços:** o cache vale 24 h. A fila dá prioridade aos itens das rotas abertas, depois aos itens da conta.
- **Inventário:** cada sincronização atualiza o que falta, as relíquias disponíveis e os Traços.
- **Tempo de missão:** começa com premissas (tabela abaixo) e depois aprende com a conta. Cada sincronização acontece no fim de uma missão, então o intervalo entre sincronizações seguidas, somado às recompensas que chegaram, estima a duração real das missões do jogador. Como o inventário não diz qual missão foi jogada, o app pede confirmação da atividade ou a infere pelas recompensas recebidas.

Premissas iniciais (minutos por recompensa nas contínuas, por missão nas demais, mais 1,5 min de carregamento e extração):

| Modo | Minutos |
| --- | --- |
| Sobrevivência | 5 por recompensa |
| Defesa | 4 por recompensa (5 ondas) |
| Interceptação | 3 por rodada |
| Escavação | 2 por escavadora |
| Disrupção | 3 por rodada |
| Captura | 2 |
| Extermínio, Resgate | 3 |
| Sabotagem, Espionagem | 4 |
| Defesa Móvel, Assassinato | 5 |

## Achados nos dados reais

- **Só 35 das 800 relíquias caem em missões hoje.** As outras 765 estão no cofre ou caem só em outras fontes. Uma peça de relíquia no cofre se consegue por relíquias já guardadas, pelo Ressurgimento Prime (Varzia) ou por troca, e a rota precisa dizer isso em vez de sugerir um farm impossível.
- **Refinar piora as peças comuns**, que caem de 25,33% para 16,67% na Radiante. Refinar só vale para peças incomuns e raras.
- **Exemplo: Alternox Prime Stock** (rara da Axi A21):
  - Intacta sozinho: 2%, ou 114 relíquias para 90% de chance.
  - Radiante sozinho: 10%, ou 22 relíquias de 100 Traços cada.
  - Radiante em grupo de 4: 34,4% por rodada, ou 6 rodadas.
  - A Axi A21 cai na rotação C de Escavação (Cholistan, Despina, Hieracon) com 9,68%. Com a premissa de 2 min por escavadora, são cerca de 83 min por relíquia, além do tempo da fissura.
- **Preços das relíquias:** 372 das 420 cartas das relíquias disponíveis têm slug no Warframe.market. A Forma e as poucas peças sem anúncio ficam com valor zero. O cache de preços ainda não cobre as peças das relíquias, então a platina por relíquia depende de incluí-las na fila de cotações.
- **Fissuras:** no momento do estudo, eram 21 fissuras ativas, de Lith a Omnia, várias no Caminho de Aço, com expiração entre 3 e 50 min.

## Implementado (aba Farm)

- **Índice** ([`ui/src/farm.rs`](ui/src/farm.rs)): todas as tabelas de drop (missões, relíquias, inimigos, bounties, atividades, sindicatos) por nome de item, com quantidade; o que cada missão dá, para mostrar o que cai junto; tabelas guardadas em cache e conferidas uma vez por dia; estado do mundo a cada minuto.
- **Tela** ([`ui/src/farm_view.rs`](ui/src/farm_view.rs)): busca em todos os itens do catálogo, nas peças de cada item e nos itens que só os guias conhecem; rotas ordenadas por tempo esperado; conjunto com a melhor rota de cada parte que falta; boosters com ícone só onde fazem efeito; moedas com rotas próprias; Platina por relíquia (sozinho e em grupo de 4), relíquias da conta e itens de missão por platina/hora; coleta registrada pelo gravador.
- **Fases do jogo:** cada rota é classificada em Início (Mercúrio a Marte), Meio (Fobos a Netuno, Lua, Deimos), Fim de jogo (Plutão em diante, Void, Kuva, Zariman, Duviri, Höllvania, Railjack) e Fim do fim (Caminho de Aço, Arbitragem, Arquimédea, missões de recompensa de nível 100+). Missões de recompensa usam o nível do nome; relíquias, o tier (Lith início, Meso/Neo meio, Axi fim) e o lugar onde caem. A tela mostra um cartão por fase com a melhor rota e o plano completo da fase escolhida.
- **Rotações somadas:** uma missão que dá o item em várias rotações conta todas no ritmo (ex.: Laomedeia paga créditos em A, B e C).
- **Rotas de guias:** [`ui/assets/farm-guides.json`](ui/assets/farm-guides.json) guarda as rotas fora das tabelas de drop, por fase e em português e inglês, com o link do guia: créditos, Endo, Platina e recursos raros (Cristal de Argônio, Célula Orokin, Telúrio, Neurodos, Sensores Neurais, Módulo de Controle, Gálio, Mórficos, Oxium, Criótico, Extrato de Nitain, Plastídeos). Para acrescentar um item, basta uma entrada com o nome em inglês; um teste confere que todas carregam.
- **Tempo de bounty:** 20 min por missão de recompensa, porque cada recompensa de etapa sai uma vez por missão.
- **Ritmo real:** o histórico (gravador) mede, para o item escolhido, quanto entrou por sincronização e o tempo entre sincronizações de até 1 hora; com 3 missões cronometradas, a tela mostra "seu ritmo real ≈ X/h" ao lado do total coletado.
- **Premissas ajustáveis** (linha abaixo do título, salvas no banco em `preferences`): fase da conta (Auto ou escolhida), ritmo (Rápido conta missões 25% mais curtas, Calmo 50% mais longas; não mexe nas rotas de guia, que já são medidas), relíquias sozinho ou em grupo de 4 (chance de alguém tirar a carta: 1 − (1 − p)^4) e preço por mediana de venda ou melhor oferta de compra.
- **Fase da conta:** Auto detecta pela conta (Essência de Aço → Fim do fim; Kuva → Fim de jogo; inventário grande → Meio; senão Início). O plano aberto ao escolher um item é o melhor da fase da conta, não o mais rápido do jogo todo.

## Proposta de implementação

1. **Obter um item.** Na ficha do item e numa tela de Rotas, listar:
   - as relíquias da conta que dão o item;
   - as relíquias que caem hoje e onde, com minutos por relíquia;
   - as fontes fora das relíquias (missão, inimigo, bounty);
   - para itens no cofre, Varzia e o preço de mercado.

   Cada linha mostra a chance, as tentativas para 50% e 90% de chance e o tempo esperado, com as premissas editáveis.
2. **Usar minhas relíquias.** Ordenar as relíquias da conta pelo que completam, pela platina esperada (sozinho e em grupo) e pelos ducados, e apontar as fissuras ativas do mesmo tier. Exige cotar as peças das relíquias.
3. **Gerar platina.** Platina por hora das atividades com dados suficientes, com a liquidez e a idade do preço visíveis.
4. **Calibração pelo histórico.** Medir a duração real das missões e o que cada sessão rendeu, e comparar com o esperado para validar ou corrigir as premissas.

## Decisões em aberto

- Premissa padrão de grupo: sozinho ou com 4 jogadores compartilhando relíquias.
- Preço de referência: mediana das ofertas de venda mais baratas (atual) ou a melhor oferta de compra (liquidez imediata).
- Inclusão de modificadores de conta (booster de recursos, Smeeta) como opção do jogador.
